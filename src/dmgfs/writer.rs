//! Writes an extracted macOS tree into a Windows folder.
//!
//! - Names are made Windows-safe (reserved characters, trailing dots/spaces, device names),
//!   and case-only collisions from case-sensitive volumes get a " (2)" suffix.
//! - Long paths go through the `\\?\` prefix.
//! - Symlinks are resolved in a final pass: directories inside the tree become junctions
//!   (no admin rights or developer mode needed), files become symlinks or copies.

use super::{FileMeta, Sink};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub struct DiskSink {
    root: PathBuf,
    /// macOS path → Windows path (for everything created so far)
    map: HashMap<Vec<String>, PathBuf>,
    /// lower-cased Windows paths, to detect case-only collisions
    taken: HashSet<String>,
    symlinks: Vec<(Vec<String>, String)>,
    /// all symlinks (kept for path resolution)
    links: HashMap<Vec<String>, String>,
    pub warnings: Vec<String>,
    pub resolved_links: u64,
    buf: Vec<u8>,
}

impl DiskSink {
    pub fn new(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root).with_context(|| format!("Zielordner {} konnte nicht angelegt werden", root.display()))?;
        let root = long_path(&std::fs::canonicalize(root)?);
        let mut map = HashMap::new();
        map.insert(Vec::new(), root.clone());
        Ok(Self { root, map, taken: HashSet::new(), symlinks: Vec::new(), links: HashMap::new(), warnings: Vec::new(), resolved_links: 0, buf: vec![0; 1 << 20] })
    }

    /// Windows path for a macOS path, creating a unique name on first use.
    fn target(&mut self, path: &[String]) -> PathBuf {
        if let Some(p) = self.map.get(path) { return p.clone(); }
        let parent = match path.split_last() {
            Some((_, parent)) => self.target(parent),
            None => return self.root.clone(),
        };
        let name = sanitize(path.last().map(String::as_str).unwrap_or("_"));
        let mut candidate = parent.join(&name);
        let mut n = 2;
        while self.taken.contains(&key(&candidate)) {
            let (stem, ext) = split_ext(&name);
            candidate = parent.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        self.taken.insert(key(&candidate));
        self.map.insert(path.to_vec(), candidate.clone());
        candidate
    }

    /// Resolve the collected symlinks. Call once after the filesystem walk.
    pub fn finish(&mut self) {
        let mut pending = std::mem::take(&mut self.symlinks);
        // links may point at other links: repeat while progress is made
        for _ in 0..8 {
            let before = pending.len();
            let mut next = Vec::new();
            for (link, target) in pending {
                match self.resolve_link(&link, &target) {
                    LinkOutcome::Done => self.resolved_links += 1,
                    LinkOutcome::Retry => next.push((link, target)),
                    // the classic "drag here to install" alias is expected, not worth a warning
                    LinkOutcome::Skip(_) if target.trim_end_matches('/') == "/Applications" => {}
                    LinkOutcome::Skip(why) => self.warnings.push(format!("Verknüpfung {} → {}: {why}", link.join("/"), target)),
                }
            }
            pending = next;
            if pending.is_empty() || pending.len() == before { break; }
        }
        for (link, target) in pending {
            self.warnings.push(format!("Verknüpfung {} → {}: Ziel fehlt", link.join("/"), target));
        }
    }

    fn resolve_link(&mut self, link: &[String], target: &str) -> LinkOutcome {
        let Some(abs) = self.resolve(link, target) else { return LinkOutcome::Skip("zeigt außerhalb des Abbilds") };
        let Some(dest) = self.map.get(&abs).cloned() else { return LinkOutcome::Retry };
        let Ok(meta) = std::fs::metadata(&dest) else { return LinkOutcome::Retry };
        let link_path = self.target(link);
        if meta.is_dir() {
            if junction::create(strip_prefix(&dest), &link_path).is_ok() { return LinkOutcome::Done; }
            // fall back to a real directory symlink (works with developer mode)
            if std::os::windows::fs::symlink_dir(&dest, &link_path).is_ok() { return LinkOutcome::Done; }
            LinkOutcome::Skip("Ordner-Verknüpfung konnte nicht angelegt werden")
        } else {
            // a copy keeps the folder self-contained (file symlinks would need developer mode anyway)
            if std::fs::copy(&dest, &link_path).is_ok() { return LinkOutcome::Done; }
            LinkOutcome::Skip("Datei konnte nicht kopiert werden")
        }
    }
}

impl DiskSink {
    /// Resolve `target` (relative to the link's folder) to a canonical macOS path,
    /// following symlinks in intermediate components. None = leaves the image.
    fn resolve(&self, link: &[String], target: &str) -> Option<Vec<String>> {
        if target.starts_with('/') { return None; }
        let mut todo: Vec<String> = target.split('/').rev().map(String::from).collect();
        let mut cur: Vec<String> = link[..link.len().saturating_sub(1)].to_vec();
        let mut hops = 0;
        while let Some(part) = todo.pop() {
            match part.as_str() {
                "" | "." => {}
                ".." => { cur.pop()?; }
                _ => {
                    cur.push(part);
                    if let Some(t) = self.links.get(&cur) {
                        hops += 1;
                        if hops > 40 || t.starts_with('/') { return None; }
                        cur.pop();
                        todo.extend(t.split('/').rev().map(String::from));
                    }
                }
            }
        }
        Some(cur)
    }
}

enum LinkOutcome { Done, Retry, Skip(&'static str) }

impl Sink for DiskSink {
    fn dir(&mut self, path: &[String]) -> Result<()> {
        let p = self.target(path);
        std::fs::create_dir_all(&p).with_context(|| format!("Ordner {} konnte nicht angelegt werden", p.display()))
    }

    fn file(&mut self, path: &[String], size: u64, data: &mut dyn Read, meta: &FileMeta) -> Result<()> {
        if let Some((_, parent)) = path.split_last() { self.dir(parent)?; }
        let p = self.target(path);
        let mut f = std::fs::File::create(&p).with_context(|| format!("Datei {} konnte nicht angelegt werden", p.display()))?;
        let mut left = size;
        while left > 0 {
            let want = left.min(self.buf.len() as u64) as usize;
            let n = data.read(&mut self.buf[..want])?;
            if n == 0 { anyhow::bail!("Dateiinhalt von {} ist kürzer als angegeben", path.join("/")); }
            f.write_all(&self.buf[..n])?;
            left -= n as u64;
        }
        if let Some(t) = meta.mtime.and_then(unix_time) { let _ = f.set_modified(t); }
        Ok(())
    }

    fn symlink(&mut self, path: &[String], target: &str) -> Result<()> {
        if let Some((_, parent)) = path.split_last() { self.dir(parent)?; }
        self.target(path); // reserve the name now so siblings don't steal it
        self.symlinks.push((path.to_vec(), target.to_string()));
        self.links.insert(path.to_vec(), target.to_string());
        Ok(())
    }
}

fn unix_time(secs: i64) -> Option<std::time::SystemTime> {
    let base = std::time::UNIX_EPOCH;
    if secs >= 0 { base.checked_add(std::time::Duration::from_secs(secs as u64)) } else { base.checked_sub(std::time::Duration::from_secs(secs.unsigned_abs())) }
}

fn key(p: &Path) -> String { p.to_string_lossy().to_lowercase() }

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') { Some(i) if i > 0 => (&name[..i], &name[i..]), _ => (name, "") }
}

/// Junction targets must be plain absolute paths.
fn strip_prefix(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}

/// `\\?\`-prefixed absolute path so paths over 260 characters work.
fn long_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.starts_with(r"\\?\") { p.to_path_buf() } else { PathBuf::from(format!(r"\\?\{s}")) }
}

/// Make one macOS file name valid on Windows.
pub fn sanitize(name: &str) -> String {
    let mut out: String = name.chars().map(|c| match c {
        // fullwidth look-alikes keep names readable
        '<' => '＜', '>' => '＞', ':' => '：', '"' => '＂', '\\' => '＼', '|' => '｜', '?' => '？', '*' => '＊', '/' => '／',
        c if (c as u32) < 0x20 => '_',
        c => c,
    }).collect();
    if out.is_empty() || out == "." || out == ".." { return "_".into(); }
    if out.ends_with('.') || out.ends_with(' ') { out.pop(); out.push('_'); }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RESERVED: [&str; 22] = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if RESERVED.contains(&stem.as_str()) { out.insert(0, '_'); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Vec<String> { s.split('/').map(String::from).collect() }

    #[test]
    fn names() {
        assert_eq!(sanitize("a:b?.txt"), "a：b？.txt");
        assert_eq!(sanitize("Icon\r"), "Icon_");
        assert_eq!(sanitize("trail."), "trail_");
        assert_eq!(sanitize("con.txt"), "_con.txt");
        assert_eq!(sanitize(".."), "_");
    }

    #[test]
    fn tree_with_links_and_collisions() {
        let dir = std::env::temp_dir().join(format!("machdock-writer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = DiskSink::new(&dir).unwrap();
        let m = FileMeta { mtime: Some(1_600_000_000), mode: 0o644 };
        s.dir(&p("A.app/Contents/Frameworks/X.framework/Versions/A")).unwrap();
        s.file(&p("A.app/Contents/Frameworks/X.framework/Versions/A/X"), 3, &mut &b"bin"[..], &m).unwrap();
        s.symlink(&p("A.app/Contents/Frameworks/X.framework/Versions/Current"), "A").unwrap();
        s.symlink(&p("A.app/Contents/Frameworks/X.framework/X"), "Versions/Current/X").unwrap();
        s.symlink(&p("A.app/abs"), "/etc/hosts").unwrap();
        s.file(&p("A.app/Readme"), 1, &mut &b"1"[..], &m).unwrap();
        s.file(&p("A.app/README"), 1, &mut &b"2"[..], &m).unwrap();
        s.finish();
        let fw = dir.join("A.app/Contents/Frameworks/X.framework");
        assert_eq!(std::fs::read(fw.join("Versions/Current/X")).unwrap(), b"bin");
        assert_eq!(std::fs::read(fw.join("X")).unwrap(), b"bin");
        assert_eq!(std::fs::read(dir.join("A.app/README (2)")).unwrap(), b"2");
        assert_eq!(s.resolved_links, 2);
        assert_eq!(s.warnings.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
