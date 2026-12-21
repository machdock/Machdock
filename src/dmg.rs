//! Opening DMG / ZIP / PKG images via 7-Zip and locating the contained `.app` bundles.

use crate::model::{AppInfo, OpenedImage, Progress};
use anyhow::{Context, Result, bail};
use std::collections::HashSet;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use walkdir::WalkDir;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_NESTED_DEPTH: usize = 4;
const MB: u64 = 1024 * 1024;

/// Root of all temporary extractions: `%TEMP%\Machdock`.
pub fn temp_root() -> PathBuf {
    std::env::temp_dir().join("Machdock")
}

/// Delete all temporary extractions (errors are ignored).
pub fn cleanup_temp() {
    let _ = std::fs::remove_dir_all(temp_root());
}

/// Locate a 7-Zip command line executable (`7z.exe`).
pub fn find_7zip() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // Bundled copy next to machdock.exe (needs 7z.dll for DMG/HFS/APFS support).
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        if dir.join("7z.dll").is_file() {
            candidates.push(dir.join("7z.exe"));
        }
        candidates.push(dir.join("7-Zip").join("7z.exe"));
    }

    // Registry (installer writes HKLM\SOFTWARE\7-Zip\Path / Path64).
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(hive).open_subkey("SOFTWARE\\7-Zip") {
                for val in ["Path64", "Path"] {
                    if let Ok(p) = key.get_value::<String, _>(val) {
                        candidates.push(PathBuf::from(p).join("7z.exe"));
                    }
                }
            }
        }
    }

    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            candidates.push(PathBuf::from(pf).join("7-Zip").join("7z.exe"));
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"));
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"));

    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            candidates.push(dir.join("7z.exe"));
            candidates.push(dir.join("7zz.exe"));
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Open a DMG (or zip/pkg/tar/…; or an already extracted `.app` folder),
/// extract it and analyse all contained `.app` bundles.
pub fn open(source: &Path, progress: &dyn Fn(Progress)) -> Result<OpenedImage> {
    let mut notes: Vec<String> = Vec::new();

    if source.is_dir() {
        let extract_dir;
        let app_dirs = if is_app_dir(source) {
            extract_dir = source.parent().map(Path::to_path_buf).unwrap_or_else(|| source.to_path_buf());
            vec![source.to_path_buf()]
        } else {
            extract_dir = source.to_path_buf();
            find_apps(source)
        };
        let apps = analyze_all(&app_dirs, &mut notes, progress, 0.0);
        if apps.is_empty() {
            notes.push(crate::i18n::tr("Keine .app in diesem Ordner gefunden.").into());
        }
        return Ok(OpenedImage { source: source.to_path_buf(), extract_dir, apps, notes });
    }

    if !source.is_file() {
        bail!("{}", crate::tf!("Datei nicht gefunden: {}", source.display()));
    }

    let seven = find_7zip();
    let extract_dir = new_extract_dir(source)?;
    progress(Progress::Status(crate::tf!("Entpacke {} …", source.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())));
    progress(Progress::Fraction(0.0));

    // Native reader first (UDIF + HFS+/APFS, no external tools); 7-Zip only as fallback / for other formats.
    let mut used_7z = false;
    match native_extract(source, &extract_dir, progress) {
        Native::Done(mut n) => notes.append(&mut n),
        Native::Fatal(e) => {
            let _ = std::fs::remove_dir_all(&extract_dir);
            return Err(e);
        }
        Native::NotApplicable(reason) => {
            let seven = seven.as_ref().with_context(|| match &reason {
                Some(r) => crate::tf!("Die Datei konnte nicht gelesen werden: {}", r),
                None => crate::i18n::tr("Dieses Dateiformat kann Machdock ohne 7-Zip nicht entpacken. \
                         DMG-Dateien gehen immer, für .pkg/.zip/.xip bitte 7-Zip installieren (https://www.7-zip.org).")
                    .into(),
            })?;
            if let Some(r) = reason {
                notes.push(crate::tf!("Eigener DMG-Leser: {} – 7-Zip wurde stattdessen verwendet.", r));
            }
            used_7z = true;
            let _ = std::fs::remove_dir_all(&extract_dir);
            std::fs::create_dir_all(&extract_dir)?;
            match run_7z(seven, source, &extract_dir, progress, 0.0, 0.7) {
                Ok(None) => {}
                Ok(Some(warning)) => notes.push(warning),
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&extract_dir);
                    return Err(e);
                }
            }
        }
    }

    let source_is_pkg = has_ext(source, "pkg") || has_ext(source, "mpkg");
    let mut saw_pkg = source_is_pkg;

    let mut app_dirs = find_apps(&extract_dir);

    // Nested containers (HFS/APFS partitions, pkg payloads, cpio, gz …).
    if let (true, Some(seven)) = (app_dirs.is_empty(), seven.as_ref()) {
        let mut processed: HashSet<PathBuf> = HashSet::new();
        let mut search_dirs = vec![extract_dir.clone()];
        for depth in 1..=MAX_NESTED_DEPTH {
            let mut containers: Vec<PathBuf> = Vec::new();
            for dir in &search_dirs {
                containers.extend(find_containers(dir).into_iter().filter(|c| !processed.contains(c)));
            }
            if containers.is_empty() {
                break;
            }
            let lo = 0.7 + 0.2 * (depth - 1) as f32 / MAX_NESTED_DEPTH as f32;
            let hi = 0.7 + 0.2 * depth as f32 / MAX_NESTED_DEPTH as f32;
            let count = containers.len();
            let mut next_dirs = Vec::new();
            for (i, c) in containers.into_iter().enumerate() {
                processed.insert(c.clone());
                if has_ext(&c, "pkg") || has_ext(&c, "mpkg") {
                    saw_pkg = true;
                }
                let fname = c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                progress(Progress::Status(crate::tf!("Entpacke enthaltenes Archiv {} …", fname)));
                let out = unique_dir(&c.with_file_name(format!("{}_inhalt", sanitize(&fname, 60))));
                if std::fs::create_dir_all(&out).is_err() {
                    continue;
                }
                let span = (hi - lo) / count.max(1) as f32;
                let a = lo + span * i as f32;
                match run_7z(seven, &c, &out, progress, a, a + span) {
                    Ok(_) => next_dirs.push(out),
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&out);
                        notes.push(crate::tf!("Enthaltenes Archiv „{}“ konnte nicht entpackt werden: {}", fname, format!("{:#}", e)));
                    }
                }
            }
            app_dirs = find_apps(&extract_dir);
            if !app_dirs.is_empty() || next_dirs.is_empty() {
                break;
            }
            search_dirs = next_dirs;
        }
    }

    if saw_pkg {
        notes.push(
            crate::i18n::tr("Enthält einen .pkg-Installer: Machdock hat dessen Payload entpackt. \
             Installationsskripte (preinstall/postinstall) werden unter Windows nicht ausgeführt.")
                .into(),
        );
    }

    let apps = analyze_all(&app_dirs, &mut notes, progress, 0.9);

    if apps.is_empty() {
        notes.push(
            crate::i18n::tr("Keine .app gefunden – evtl. ist der Inhalt ein Installer (.pkg) oder ein Dokument.").into(),
        );
        if saw_pkg {
            notes.push(
                crate::i18n::tr("Manche .pkg-Payloads (pbzx-komprimiert) kann 7-Zip nicht entpacken.").into(),
            );
        }
    } else if used_7z && has_symlink_stubs(&app_dirs) {
        notes.push(
            crate::i18n::tr("Hinweis: macOS-Symlinks wurden von 7-Zip als kleine Platzhalter-Dateien entpackt. \
             Für die Analyse ist das unkritisch.")
                .into(),
        );
    }

    progress(Progress::Fraction(1.0));
    Ok(OpenedImage { source: source.to_path_buf(), extract_dir, apps, notes })
}

enum Native {
    Done(Vec<String>),
    /// not a disk image we can read natively (None) or a recoverable failure (Some(reason))
    NotApplicable(Option<String>),
    /// definitive failure, no point trying 7-Zip (e.g. encrypted)
    Fatal(anyhow::Error),
}

fn looks_like_disk_image(source: &Path) -> bool {
    ["dmg", "img", "smi", "sparseimage", "cdr", "iso", "hfs", "apfs"].iter().any(|e| has_ext(source, e))
        || crate::dmgfs::FileDev::open(source).map(|f| crate::dmgfs::udif::is_udif(&f)).unwrap_or(false)
}

fn native_extract(source: &Path, dest: &Path, progress: &dyn Fn(Progress)) -> Native {
    if !looks_like_disk_image(source) {
        return Native::NotApplicable(None);
    }
    if let Ok(f) = crate::dmgfs::FileDev::open(source) {
        if crate::dmgfs::udif::is_encrypted(&f) {
            return Native::Fatal(anyhow::anyhow!("{}", crate::i18n::tr("Diese DMG ist mit einem Passwort verschlüsselt. Verschlüsselte DMGs kann Machdock nicht öffnen.")));
        }
    }
    let last = std::cell::Cell::new(-1i32);
    let cb = |f: f32| {
        let pct = (f * 100.0) as i32;
        if pct != last.get() {
            last.set(pct);
            progress(Progress::Fraction(f * 0.7));
        }
    };
    match crate::dmgfs::extract_image(source, dest, &cb) {
        Ok(r) => {
            let mut notes = Vec::new();
            let w = r.stats.warnings.len();
            if w > 0 {
                let first: Vec<&str> = r.stats.warnings.iter().take(3).map(String::as_str).collect();
                notes.push(crate::tf!("{} Hinweis(e) beim Entpacken, z. B.: {}", w, first.join("; ")));
            }
            Native::Done(notes)
        }
        Err(e) => Native::NotApplicable(Some(format!("{e:#}"))),
    }
}

// ---------------------------------------------------------------------------
// Analysis helpers
// ---------------------------------------------------------------------------

fn analyze_all(
    app_dirs: &[PathBuf],
    notes: &mut Vec<String>,
    progress: &dyn Fn(Progress),
    start: f32,
) -> Vec<AppInfo> {
    let mut apps = Vec::new();
    let n = app_dirs.len().max(1) as f32;
    for (i, dir) in app_dirs.iter().enumerate() {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        progress(Progress::Status(crate::tf!("Analysiere {} …", name)));
        progress(Progress::Fraction(start + (1.0 - start) * i as f32 / n));
        match crate::bundle::analyze(dir) {
            Ok(info) => apps.push(info),
            Err(e) => notes.push(crate::tf!("„{}“ konnte nicht analysiert werden: {}", name, format!("{:#}", e))),
        }
    }
    apps.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
    apps
}

fn is_app_dir(p: &Path) -> bool {
    p.is_dir() && has_ext(p, "app")
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn skip_entry(e: &walkdir::DirEntry) -> bool {
    let n = e.file_name().to_string_lossy();
    n == "__MACOSX" || n.starts_with("._") || n == ".Trashes" || n == ".fseventsd" || n == ".HFS+ Private Directory Data\r"
}

/// Find top-level `.app` directories (does not descend into found bundles).
fn find_apps(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut it = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !skip_entry(e));
    while let Some(entry) = it.next() {
        let Ok(e) = entry else { continue };
        if e.depth() > 0 && e.file_type().is_dir() && has_ext(e.path(), "app") {
            found.push(e.into_path());
            it.skip_current_dir();
        }
    }
    found
}

/// Find files that look like nested disk images / archives.
fn find_containers(root: &Path) -> Vec<PathBuf> {
    const EXTS: &[&str] = &[
        "hfs", "hfsx", "apfs", "img", "dmg", "pkg", "mpkg", "cpio", "gz", "xar", "tar", "bz2", "xz",
        "zip", "sparseimage", "sparsebundle", "pax",
    ];
    let mut out = Vec::new();
    let mut it = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !skip_entry(e));
    while let Some(entry) = it.next() {
        let Ok(e) = entry else { continue };
        if e.depth() > 0 && e.file_type().is_dir() && has_ext(e.path(), "app") {
            it.skip_current_dir();
            continue;
        }
        if !e.file_type().is_file() {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        if size < 512 {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_lowercase();
        let ext_match = Path::new(&name)
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| EXTS.contains(&x));
        // 7-Zip names the cpio archive inside a gzipped payload "Payload~".
        let is_payload = name == "payload" || name == "payload~" || name.starts_with("payload.");
        let is_partition = size > MB && (name.contains("apple_hfs") || name.contains("apple_apfs"));
        if ext_match || is_payload || is_partition {
            out.push(e.into_path());
        }
    }
    out
}

/// Detects `Versions/Current` placeholders written instead of symlinks.
fn has_symlink_stubs(app_dirs: &[PathBuf]) -> bool {
    app_dirs.iter().any(|app| {
        WalkDir::new(app.join("Contents").join("Frameworks"))
            .max_depth(3)
            .follow_links(false)
            .into_iter()
            .take(5_000)
            .flatten()
            .any(|e| {
                e.file_type().is_file()
                    && e.file_name() == "Current"
                    && e.metadata().is_ok_and(|m| m.len() < 256)
            })
    })
}

// ---------------------------------------------------------------------------
// Extraction
// ---------------------------------------------------------------------------

fn sanitize(s: &str, max: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' })
        .take(max)
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() { "image".into() } else { cleaned }
}

fn unique_dir(base: &Path) -> PathBuf {
    if !base.exists() {
        return base.to_path_buf();
    }
    for i in 2..10_000 {
        let mut s = base.as_os_str().to_owned();
        s.push(format!("-{i}"));
        let p = PathBuf::from(s);
        if !p.exists() {
            return p;
        }
    }
    base.to_path_buf()
}

fn new_extract_dir(source: &Path) -> Result<PathBuf> {
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = unique_dir(&temp_root().join(format!("{}-{ts}", sanitize(&stem, 32))));
    std::fs::create_dir_all(&dir)
        .with_context(|| crate::tf!("Temporärer Ordner konnte nicht erstellt werden: {}", dir.display()))?;
    Ok(dir)
}

fn dir_has_content(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut rd| rd.next().is_some())
}

fn tail(s: &str, max_chars: usize) -> String {
    let s = s.trim();
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        format!("…{}", s.chars().skip(count - max_chars).collect::<String>())
    }
}

/// Run `7z x` and report progress mapped into `lo..hi`.
/// Ok(Some(note)) = finished with warnings that are not fatal.
fn run_7z(
    seven: &Path,
    archive: &Path,
    out_dir: &Path,
    progress: &dyn Fn(Progress),
    lo: f32,
    hi: f32,
) -> Result<Option<String>> {
    let mut out_arg = std::ffi::OsString::from("-o");
    out_arg.push(out_dir.as_os_str());

    let mut child = Command::new(seven)
        .arg("x")
        .arg("-y")
        .arg("-aoa")
        .arg("-bsp1")
        .arg("-bso0")
        .arg("-bse2")
        // Dummy password: encrypted images fail fast instead of waiting for input.
        .arg("-pMachdockKeinPasswort")
        .arg(out_arg)
        .arg("--")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .with_context(|| crate::tf!("7-Zip konnte nicht gestartet werden ({})", seven.display()))?;

    let stderr_handle = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    if let Some(mut stdout) = child.stdout.take() {
        let mut buf = [0u8; 4096];
        let mut pending = String::new();
        let mut last = -1i32;
        loop {
            let n = match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            pending.push_str(&String::from_utf8_lossy(&buf[..n]));
            // Progress segments are separated by \r, \n or backspaces.
            while let Some(pos) = pending.find(['\r', '\n', '\u{8}']) {
                let seg: String = pending.drain(..=pos).collect();
                if let Some(pct) = parse_percent(&seg)
                    && pct as i32 != last
                {
                    last = pct as i32;
                    progress(Progress::Fraction(lo + (hi - lo) * (pct.min(100) as f32 / 100.0)));
                }
            }
            if pending.len() > 4096 {
                pending.clear();
            }
        }
        if let Some(pct) = parse_percent(&pending) {
            progress(Progress::Fraction(lo + (hi - lo) * (pct.min(100) as f32 / 100.0)));
        }
    }

    let status = child.wait().context(crate::i18n::tr("Warten auf 7-Zip fehlgeschlagen"))?;
    let stderr = stderr_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let code = status.code().unwrap_or(-1);
    let lower = stderr.to_lowercase();
    let archive_name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    if code == 0 {
        return Ok(None);
    }

    if lower.contains("wrong password") || lower.contains("encrypted") {
        bail!("{}", crate::tf!("„{}“ ist verschlüsselt (passwortgeschützt). Verschlüsselte Images werden nicht unterstützt.", archive_name));
    }

    // 7-Zip often reports warnings/errors for DMGs (e.g. trailing data, symlinks)
    // but still extracts everything useful.
    if (code == 1 || code == 2) && dir_has_content(out_dir) {
        let lines: Vec<&str> = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let symlink_errors = lines.iter().filter(|l| l.to_lowercase().contains("symbolic link")).count();
        let other: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|l| !l.to_lowercase().contains("symbolic link") && !l.starts_with("WARNINGS"))
            .collect();
        if symlink_errors > 0 && other.iter().all(|l| !l.starts_with("ERROR")) {
            return Ok(Some(crate::tf!("Hinweis: {} macOS-Symlink(s) aus „{}“ konnten nicht angelegt werden \
                 (Windows erlaubt das nur mit Admin-Rechten oder im Entwicklermodus). \
                 Für die Analyse ist das meist unkritisch.", symlink_errors, archive_name)));
        }
        return Ok(Some(crate::tf!("7-Zip meldete Warnungen beim Entpacken von „{}“ (Code {}). \
             Der Inhalt wurde trotzdem entpackt.\n{}", archive_name, code, tail(&other.join("\n"), 600))));
    }

    let reason = if lower.contains("can not open the file as archive")
        || lower.contains("cannot open the file as archive")
        || lower.contains("is not archive")
    {
        crate::i18n::tr("Das Dateiformat wird von 7-Zip nicht erkannt (keine gültige DMG/ZIP/PKG-Datei oder beschädigt).")
    } else if lower.contains("unsupported method") || lower.contains("unsupported feature") || lower.contains("lzfse") {
        crate::i18n::tr("Die Komprimierungsmethode wird nicht unterstützt (z. B. LZFSE/ULMO bei neueren DMGs). \
         Bitte 7-Zip auf die neueste Version aktualisieren.")
    } else if lower.contains("data error") || lower.contains("crc failed") || lower.contains("unexpected end") {
        crate::i18n::tr("Die Datei ist beschädigt oder unvollständig (z. B. abgebrochener Download).")
    } else if lower.contains("not enough space") || lower.contains("disk full") {
        crate::i18n::tr("Nicht genügend Speicherplatz zum Entpacken.")
    } else {
        crate::i18n::tr("7-Zip konnte die Datei nicht entpacken.")
    };
    bail!("{}", crate::tf!("{}\n7-Zip (Code {}): {}", reason, code, tail(&stderr, 1500)));
}

/// Parse a 7-Zip `-bsp1` progress segment like " 42% 13 - file".
fn parse_percent(seg: &str) -> Option<u32> {
    let idx = seg.find('%')?;
    let num = seg[..idx].split_whitespace().last()?;
    num.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent() {
        assert_eq!(parse_percent("  42% 13 - foo"), Some(42));
        assert_eq!(parse_percent("100%"), Some(100));
        assert_eq!(parse_percent("abc"), None);
    }

    #[test]
    fn sanitize_names() {
        assert_eq!(sanitize("My App: 1.0", 32), "My App_ 1.0");
        assert_eq!(sanitize("...", 32), "image");
    }
}
