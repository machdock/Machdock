//! Native, dependency-light DMG reader: UDIF container → partition → HFS+/APFS → files on disk.
//! No 7-Zip, no macOS tools. Everything here is read-only towards the image.

#[allow(dead_code)]
pub mod udif;      // UDIF container ("koly" trailer, blkx tables, chunk codecs)
pub mod adc;       // Apple Data Compression (old UDCO images)
pub mod decmpfs;   // transparent file compression (com.apple.decmpfs), shared by HFS+ and APFS
pub mod hfsplus;   // HFS+ / HFSX reader
pub mod apfs;      // APFS reader
pub mod writer;    // writes extracted trees to a Windows folder

use anyhow::Result;
use std::sync::Arc;

/// Random-access, thread-safe byte source (a file, a decompressed UDIF partition, a slice of either).
pub trait ReadAt: Send + Sync {
    /// Fill `buf` completely from `off`. Reading past `size()` is an error.
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()>;
    fn size(&self) -> u64;
}

/// A plain file on disk.
pub struct FileDev { file: std::fs::File, len: u64 }
impl FileDev {
    pub fn open(p: &std::path::Path) -> std::io::Result<Self> {
        let file = std::fs::File::open(p)?;
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }
}
impl ReadAt for FileDev {
    fn read_at(&self, mut off: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
        use std::os::windows::fs::FileExt;
        if off + buf.len() as u64 > self.len { return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "read past end of file")); }
        while !buf.is_empty() {
            let n = self.file.seek_read(buf, off)?;
            if n == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()); }
            off += n as u64; buf = &mut buf[n..];
        }
        Ok(())
    }
    fn size(&self) -> u64 { self.len }
}

/// A window `[off, off+len)` into another device.
pub struct SubDev { pub inner: Arc<dyn ReadAt>, pub off: u64, pub len: u64 }
impl ReadAt for SubDev {
    fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if off + buf.len() as u64 > self.len { return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "read past end of partition")); }
        self.inner.read_at(self.off + off, buf)
    }
    fn size(&self) -> u64 { self.len }
}

/// Where a filesystem reader puts what it finds. Paths are the macOS path components
/// below the volume root, already decoded to Rust strings (HFS+ ':' ↔ '/' swapped back to '/'-free names).
pub trait Sink {
    fn dir(&mut self, path: &[String]) -> Result<()>;
    /// `data` yields exactly `size` bytes (decompressed if the file used decmpfs).
    fn file(&mut self, path: &[String], size: u64, data: &mut dyn std::io::Read, meta: &FileMeta) -> Result<()>;
    fn symlink(&mut self, path: &[String], target: &str) -> Result<()>;
}

#[derive(Debug, Clone, Default)]
pub struct FileMeta {
    /// seconds since the Unix epoch
    pub mtime: Option<i64>,
    #[allow(dead_code)]
    pub mode: u16,
}

/// Progress callback: (bytes done, bytes total) of the file data being extracted.
pub type ProgressFn<'a> = &'a dyn Fn(u64, u64);

#[derive(Debug, Default, Clone)]
pub struct Stats { pub dirs: u64, pub files: u64, pub symlinks: u64, pub bytes: u64, pub warnings: Vec<String> }

/// Which filesystem lives on a device (by superblock magic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsKind { HfsPlus, Apfs }
pub fn detect_fs(dev: &dyn ReadAt) -> Option<FsKind> {
    let mut b = [0u8; 4];
    if hfsplus::probe(dev) { return Some(FsKind::HfsPlus); }
    if dev.size() >= 36 && dev.read_at(32, &mut b).is_ok() && &b == b"NXSB" { return Some(FsKind::Apfs); }
    None
}

/// Result of extracting a whole disk image.
#[derive(Debug, Default)]
pub struct ImageReport { pub volumes: Vec<String>, pub stats: Stats, pub resolved_links: u64 }

/// Extract every HFS+/APFS volume of a DMG (or raw disk image) into `dest`.
/// With several volumes each gets its own subfolder. `progress` receives 0.0..=1.0.
pub fn extract_image(path: &std::path::Path, dest: &std::path::Path, progress: &dyn Fn(f32)) -> Result<ImageReport> {
    use anyhow::{bail, Context};
    let file: Arc<dyn ReadAt> = Arc::new(FileDev::open(path).with_context(|| format!("{} konnte nicht geöffnet werden", path.display()))?);
    if udif::is_encrypted(file.as_ref()) {
        bail!("Diese DMG ist mit einem Passwort verschlüsselt. Verschlüsselte DMGs kann Machdock nicht öffnen.");
    }
    // Compressed partitions are first unpacked in parallel into temp files (fast, all cores);
    // if that fails (e.g. disk full) the lazy, chunk-cached device is used instead.
    let mut temps: Vec<std::path::PathBuf> = Vec::new();
    let volumes = if udif::is_udif(file.as_ref()) {
        let img = udif::Udif::open(file)?;
        let wanted: Vec<(usize, String)> = img.partitions().iter()
            .filter(|p| detect_fs(img.partition_dev(p.index).as_ref()).is_some())
            .map(|p| (p.index, p.name.clone())).collect();
        if wanted.is_empty() {
            img.fs_volumes()
        } else {
            let tmp_dir = std::env::temp_dir().join("Machdock");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let n = wanted.len();
            let mut v = Vec::new();
            for (k, (idx, name)) in wanted.into_iter().enumerate() {
                let tmp = tmp_dir.join(format!("partition-{}-{}-{idx}.raw", std::process::id(), stamp()));
                let cb = |d: u64, t: u64| progress(0.4 * (k as f32 + d as f32 / t.max(1) as f32) / n as f32);
                match img.unpack_partition(idx, &tmp, &cb) {
                    Ok(dev) => { temps.push(tmp); v.push((name, dev)); }
                    Err(_) => { let _ = std::fs::remove_file(&tmp); v.push((name, img.partition_dev(idx))); }
                }
            }
            v
        }
    } else {
        udif::find_fs_partitions(file)
    };
    let result = extract_volumes(volumes, dest, &|f| progress(0.4 + 0.6 * f));
    for t in temps { let _ = std::fs::remove_file(t); }
    let report = result?;
    progress(1.0);
    Ok(report)
}

fn stamp() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
}

fn extract_volumes(volumes: Vec<(String, Arc<dyn ReadAt>)>, dest: &std::path::Path, progress: &dyn Fn(f32)) -> Result<ImageReport> {
    use anyhow::{bail, Context};
    if volumes.is_empty() {
        bail!("In diesem Abbild wurde kein Mac-Dateisystem (HFS+ oder APFS) gefunden.");
    }
    let mut report = ImageReport::default();
    let n = volumes.len();
    for (i, (part_name, dev)) in volumes.into_iter().enumerate() {
        let kind = detect_fs(dev.as_ref());
        let label = match kind {
            Some(FsKind::HfsPlus) => hfsplus::volume_name(dev.clone()).ok(),
            Some(FsKind::Apfs) => apfs::volume_names(dev.clone()).ok().and_then(|v| v.into_iter().next()),
            None => None,
        }.filter(|s| !s.trim().is_empty()).unwrap_or(part_name);
        let Some(kind) = kind else {
            report.stats.warnings.push(format!("Partition „{label}“: unbekanntes Dateisystem, übersprungen"));
            continue;
        };
        let out = if n > 1 { dest.join(writer::sanitize(&label)) } else { dest.to_path_buf() };
        let mut sink = writer::DiskSink::new(&out)?;
        let cb = |done: u64, total: u64| {
            let f = if total == 0 { 1.0 } else { (done as f64 / total as f64) as f32 };
            progress((i as f32 + f.clamp(0.0, 1.0)) / n as f32);
        };
        let stats = match kind {
            FsKind::HfsPlus => hfsplus::extract(dev, &mut sink, &cb),
            FsKind::Apfs => apfs::extract(dev, &mut sink, &cb),
        }.with_context(|| format!("Volume „{label}“ konnte nicht gelesen werden"))?;
        sink.finish();
        report.resolved_links += sink.resolved_links;
        report.stats.dirs += stats.dirs;
        report.stats.files += stats.files;
        report.stats.symlinks += stats.symlinks;
        report.stats.bytes += stats.bytes;
        report.stats.warnings.extend(stats.warnings);
        report.stats.warnings.extend(sink.warnings);
        report.volumes.push(label);
    }
    Ok(report)
}
