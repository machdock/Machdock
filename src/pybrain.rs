//! Python "brain" bundles: Mac apps whose real logic is a pure-Python package shipped with
//! its own CPython in `Contents/Resources/brain` (manifest.json + python/). The Mac binary
//! itself (Swift UI shell) cannot run, but the brain can: Machdock installs the official
//! Windows build of the same CPython minor version from python.org, the pinned dependencies
//! as Windows wheels from PyPI (every download is SHA-256 checked), and copies the app's own
//! package from the bundle. A native Machdock window (`src/freefall/`, the original app's UI ported to Win32) then talks to it.

use crate::model::{Progress, PyDist, PythonCore};
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Overlay folder with Machdock's own Python files (kept apart from the app's code).
pub const OVERLAY_DIR: &str = "machdock-overlay";
/// Written into the install dir: what was installed (read by the brain window).
pub const BRAIN_INFO: &str = "brain.json";

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub version: String,
    /// Hash of the macOS artifact in the bundle; informational only (Windows wheels differ).
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainManifest {
    /// Full CPython version of the bundled runtime, e.g. "3.13.18".
    pub python: String,
    /// The app's own Python package (import name), e.g. "freefall".
    pub package: String,
    pub package_version: String,
    pub dependencies: Vec<Dependency>,
}

impl BrainManifest {
    /// "3.13" from "3.13.18".
    pub fn python_minor(&self) -> String {
        self.python.split('.').take(2).collect::<Vec<_>>().join(".")
    }
    /// "cp313" from "3.13.18".
    #[cfg(test)]
    pub fn cp_tag(&self) -> String {
        format!("cp{}", self.python.split('.').take(2).collect::<String>())
    }
}

/// Parses `brain/manifest.json`. The app package is the top-level object that has a
/// `version` and is neither the runtime nor the dependency list.
pub fn parse_manifest(text: &str) -> Result<BrainManifest> {
    let v: serde_json::Value = serde_json::from_str(text).context("manifest.json ist kein gültiges JSON")?;
    let obj = v.as_object().ok_or_else(|| anyhow!("manifest.json hat ein unbekanntes Format"))?;
    let python = obj
        .get("runtime")
        .and_then(|r| r.get("python"))
        .and_then(|p| p.as_str())
        .ok_or_else(|| anyhow!("manifest.json nennt keine Python-Version"))?
        .to_string();
    if python.split('.').count() < 2 || !python.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
        bail!("Unbekannte Python-Version im Manifest: {python}");
    }
    let (package, package_version) = obj
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "runtime" | "dependencies" | "python"))
        .find_map(|(k, v)| Some((k.clone(), v.get("version")?.as_str()?.to_string())))
        .ok_or_else(|| anyhow!("manifest.json nennt kein Python-Paket"))?;
    if !is_identifier(&package) {
        bail!("Ungültiger Paketname im Manifest: {package}");
    }
    let mut dependencies = Vec::new();
    for d in obj.get("dependencies").and_then(|d| d.as_array()).into_iter().flatten() {
        let (Some(name), Some(version)) = (d.get("name").and_then(|n| n.as_str()), d.get("version").and_then(|n| n.as_str())) else {
            continue;
        };
        if !valid_dist_name(name) || !valid_version(version) {
            bail!("Ungültige Abhängigkeit im Manifest: {name} {version}");
        }
        dependencies.push(Dependency {
            name: name.to_string(),
            version: version.to_string(),
            sha256: d.get("sha256").and_then(|s| s.as_str()).map(str::to_string),
        });
    }
    Ok(BrainManifest { python, package, package_version, dependencies })
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty() && !s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn valid_dist_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn valid_version(s: &str) -> bool {
    !s.is_empty() && s.len() < 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '!'))
}

/// PEP 503 name normalisation: lowercase, runs of `-_.` become one `-`.
pub fn normalize_name(s: &str) -> String {
    let mut out = String::new();
    let mut sep = false;
    for c in s.chars() {
        if matches!(c, '-' | '_' | '.') {
            sep = true;
        } else {
            if sep && !out.is_empty() {
                out.push('-');
            }
            sep = false;
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

/// Detects a brain bundle: `Contents/Resources/brain/manifest.json` plus a bundled
/// site-packages folder that holds the package's source.
pub fn detect(resources: &Path) -> Option<(PathBuf, BrainManifest)> {
    let brain = resources.join("brain");
    let text = fs::read_to_string(brain.join("manifest.json")).ok()?;
    let m = parse_manifest(&text).ok()?;
    let sp = bundled_site_packages(&brain, &m)?;
    sp.join(&m.package).join("__init__.py").is_file().then_some((brain, m))
}

/// `brain/python/lib/pythonX.Y/site-packages` (POSIX layout of the bundled CPython).
fn bundled_site_packages(brain: &Path, m: &BrainManifest) -> Option<PathBuf> {
    let p = brain.join("python").join("lib").join(format!("python{}", m.python_minor())).join("site-packages");
    p.is_dir().then_some(p)
}

// ---------------------------------------------------------------------------
// Requires-Dist (platform markers of the app package itself)
// ---------------------------------------------------------------------------

#[cfg(test)]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PlatformDeps {
    /// Normalised names only needed on macOS (`sys_platform == "darwin"`).
    pub darwin_only: Vec<String>,
    /// (name, pinned version) only needed on Windows (`sys_platform == "win32"`).
    pub windows_only: Vec<(String, String)>,
}

/// Reads `Requires-Dist` lines of a METADATA file and sorts out the platform-specific ones.
#[cfg(test)]
pub fn platform_deps(metadata: &str) -> PlatformDeps {
    let mut out = PlatformDeps::default();
    for line in metadata.lines() {
        if line.trim().is_empty() {
            break; // end of the header block; the long description follows
        }
        let Some(spec) = line.strip_prefix("Requires-Dist:") else { continue };
        let (req, marker) = spec.split_once(';').map(|(a, b)| (a, b.trim())).unwrap_or((spec, ""));
        let req = req.trim();
        let name_end = req.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).unwrap_or(req.len());
        let name = normalize_name(&req[..name_end]);
        let marker = marker.replace('\'', "\"").replace(' ', "");
        if marker.contains("sys_platform==\"darwin\"") {
            out.darwin_only.push(name);
        } else if marker.contains("sys_platform==\"win32\"") && !marker.contains("extra==") {
            if let Some(v) = req[name_end..].trim().strip_prefix("==") {
                out.windows_only.push((name, v.trim().to_string()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Wheels
// ---------------------------------------------------------------------------

/// Python / ABI / platform tags of a wheel file name (each may be a `.`-joined set).
fn wheel_tags(filename: &str) -> Option<(Vec<String>, Vec<String>, Vec<String>)> {
    let stem = filename.strip_suffix(".whl")?;
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() != 5 && parts.len() != 6 {
        return None;
    }
    let n = parts.len();
    let split = |s: &str| s.split('.').map(str::to_ascii_lowercase).collect::<Vec<_>>();
    Some((split(parts[n - 3]), split(parts[n - 2]), split(parts[n - 1])))
}

/// How well a wheel fits 64-bit Windows CPython `cp` (e.g. "cp313"); 0 = unusable.
/// 4: cp313-cp313-win_amd64, 3: cpXY-abi3-win_amd64 (XY <= 313), 2: py3-none-win_amd64, 1: pure Python.
pub fn wheel_score(filename: &str, cp: &str) -> u8 {
    let Some((py, abi, plat)) = wheel_tags(filename) else { return 0 };
    let cp_num: u32 = cp.trim_start_matches("cp").parse().unwrap_or(0);
    let win = plat.iter().any(|p| p == "win_amd64");
    let any = plat.iter().any(|p| p == "any");
    let py3 = py.iter().any(|t| t == "py3" || t == cp || (t.starts_with("py3") && t[3..].chars().all(|c| c.is_ascii_digit())));
    if win && abi.iter().any(|a| a == cp) && py.iter().any(|t| t == cp) {
        return 4;
    }
    if win && abi.iter().any(|a| a == "abi3")
        && py.iter().any(|t| t.strip_prefix("cp").and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n >= 30 && n <= cp_num))
    {
        return 3;
    }
    if win && abi.iter().any(|a| a == "none") && py3 {
        return 2;
    }
    if any && abi.iter().any(|a| a == "none") && py3 {
        return 1;
    }
    0
}

#[derive(Debug, Clone, Deserialize)]
pub struct PypiFile {
    pub filename: String,
    pub url: String,
    #[serde(default)]
    pub packagetype: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub yanked: bool,
    pub digests: BTreeMap<String, String>,
}

impl PypiFile {
    fn sha256(&self) -> Option<&str> {
        self.digests.get("sha256").map(String::as_str).filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
    }
}

/// The best Windows wheel among a release's files.
pub fn select_wheel<'a>(files: &'a [PypiFile], cp: &str) -> Option<&'a PypiFile> {
    files
        .iter()
        .filter(|f| f.packagetype == "bdist_wheel" && !f.yanked && f.sha256().is_some())
        .map(|f| (wheel_score(&f.filename, cp), f))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s)
        .map(|(_, f)| f)
}

/// Where a wheel entry goes, relative to the Python home (`Lib\site-packages\…` normally).
/// `None` for entries that are not installed (headers, unsafe paths).
pub fn wheel_target(entry: &Path) -> Option<PathBuf> {
    let mut comps = entry.components();
    let first = comps.next()?.as_os_str().to_string_lossy().to_string();
    let site = PathBuf::from("Lib").join("site-packages");
    if first.ends_with(".data") {
        let kind = comps.next()?.as_os_str().to_string_lossy().to_ascii_lowercase();
        let rest: PathBuf = comps.collect();
        if rest.as_os_str().is_empty() {
            return None;
        }
        return match kind.as_str() {
            "purelib" | "platlib" => Some(site.join(rest)),
            "scripts" => Some(PathBuf::from("Scripts").join(rest)),
            "data" => Some(rest),
            _ => None, // headers: not needed at runtime
        };
    }
    Some(site.join(entry))
}

/// Unpacks a wheel into the Python home. Paths are sanitised by `enclosed_name`.
pub fn extract_wheel(wheel: &Path, python_home: &Path) -> Result<usize> {
    let f = fs::File::open(wheel).with_context(|| format!("{} konnte nicht geöffnet werden", wheel.display()))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f))
        .with_context(|| format!("{} ist kein gültiges Wheel", file_name(wheel)))?;
    let mut n = 0;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let Some(rel) = e.enclosed_name() else { continue };
        let Some(target) = wheel_target(&rel) else { continue };
        let dst = python_home.join(target);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?;
        }
        let mut out = fs::File::create(&dst).with_context(|| format!("{} konnte nicht geschrieben werden", dst.display()))?;
        std::io::copy(&mut e, &mut out)?;
        n += 1;
    }
    Ok(n)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Natural version comparison ("1.10" > "1.9").
fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| -> Vec<(u64, String)> {
        s.split(|c: char| c == '.' || c == '-' || c == '+')
            .map(|p| {
                let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
                (digits.parse().unwrap_or(0), p[digits.len()..].to_string())
            })
            .collect()
    };
    key(a).cmp(&key(b))
}

fn is_final_release(v: &str) -> bool {
    v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

// ---------------------------------------------------------------------------
// Network (python.org + pypi.org only)
// ---------------------------------------------------------------------------

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().user_agent("Machdock").timeout_global(Some(std::time::Duration::from_secs(600))).build().into()
}

/// Small text file (checksum lists) from an allowed host.
pub(crate) fn get_text(url: &str) -> Result<String> {
    let mut r = agent().get(url).call().with_context(|| format!("Abruf fehlgeschlagen: {url}"))?;
    r.body_mut().with_config().limit(8 << 20).read_to_string().with_context(|| format!("Antwort unvollständig: {url}"))
}

pub(crate) fn get_json(url: &str) -> Result<serde_json::Value> {
    let mut r = agent().get(url).call().with_context(|| format!("Abruf fehlgeschlagen: {url}"))?;
    let text = r.body_mut().with_config().limit(64 << 20).read_to_string().with_context(|| format!("Antwort unvollständig: {url}"))?;
    serde_json::from_str(&text).with_context(|| format!("Unerwartete Antwort von {url}"))
}

fn sha256_file(p: &Path) -> Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads `url` into `dest` unless a cached copy with the right hash is there.
/// Returns the number of bytes downloaded (0 = from cache).
pub(crate) fn fetch_verified(url: &str, sha256: &str, dest: &Path, on_bytes: &dyn Fn(u64, Option<u64>)) -> Result<u64> {
    let want = sha256.to_ascii_lowercase();
    if dest.is_file() && sha256_file(dest).is_ok_and(|h| h == want) {
        return Ok(0);
    }
    if !(url.starts_with("https://files.pythonhosted.org/") || url.starts_with("https://www.python.org/") || url.starts_with("https://nodejs.org/dist/")) {
        bail!("Unerwartete Download-Adresse: {url}");
    }
    let part = dest.with_extension("part");
    let mut resp = agent().get(url).call().with_context(|| format!("Download fehlgeschlagen: {url}"))?;
    let total = resp.body().content_length();
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let mut out = fs::File::create(&part).context("Cache-Datei konnte nicht angelegt werden")?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).context("Download abgebrochen")?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        h.update(&buf[..n]);
        done += n as u64;
        on_bytes(done, total);
    }
    out.flush()?;
    drop(out);
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        let _ = fs::remove_file(&part);
        bail!("Prüfsumme stimmt nicht: {} – Download verworfen.", file_name(dest));
    }
    let _ = fs::remove_file(dest);
    fs::rename(&part, dest)?;
    Ok(done)
}

/// Newest final Windows release of CPython `minor` (e.g. "3.13") from python.org's
/// install-manager index.
fn newest_python(minor: &str) -> Result<String> {
    let id = format!("pythoncore-{minor}-64");
    let mut url = "https://www.python.org/ftp/python/index-windows.json".to_string();
    for _ in 0..4 {
        let j = get_json(&url)?;
        let found = j["versions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|e| e["id"].as_str() == Some(id.as_str()))
            .filter_map(|e| e["sort-version"].as_str())
            .filter(|v| is_final_release(v))
            .max_by(|a, b| version_cmp(a, b))
            .map(str::to_string);
        if let Some(v) = found {
            return Ok(v);
        }
        match j["next"].as_str() {
            Some(n) if !n.contains('/') && n.ends_with(".json") => url = format!("https://www.python.org/ftp/python/{n}"),
            _ => break,
        }
    }
    bail!("Für Python {minor} gibt es auf python.org keine Windows-Version.")
}

/// URL and SHA-256 of the full Windows build (with Tcl/Tk, which the embeddable one lacks).
fn full_python(minor: &str, version: &str) -> Result<(String, String)> {
    let id = format!("pythoncore-{minor}-64");
    let j = get_json("https://www.python.org/ftp/python/index-windows.json")?;
    let e = j["versions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["id"].as_str() == Some(id.as_str()) && e["sort-version"].as_str() == Some(version))
        .ok_or_else(|| anyhow!("python.org bietet Python {version} nicht als vollständiges Windows-Paket an."))?;
    match (e["url"].as_str(), e["hash"]["sha256"].as_str()) {
        (Some(u), Some(h)) if u.ends_with(".zip") && h.len() == 64 => Ok((u.to_string(), h.to_string())),
        _ => bail!("python.org nennt keine Prüfsumme für Python {version}."),
    }
}

/// SHA-256 of a python.org release file, from the SPDX document python.org publishes next to it.
fn python_org_sha256(version: &str, file: &str) -> Result<String> {
    let j = get_json(&format!("https://www.python.org/ftp/python/{version}/{file}.spdx.json"))?;
    j["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["packageFileName"].as_str() == Some(file))
        .flat_map(|p| p["checksums"].as_array().cloned().unwrap_or_default())
        .find(|c| c["algorithm"].as_str() == Some("SHA256"))
        .and_then(|c| c["checksumValue"].as_str().map(str::to_ascii_lowercase))
        .filter(|h| h.len() == 64)
        .ok_or_else(|| anyhow!("python.org nennt keine Prüfsumme für {file}."))
}

/// A resolved dependency: which wheel will be installed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resolved {
    pub name: String,
    pub pinned: String,
    pub version: String,
    pub filename: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

fn pypi_files(name: &str, version: &str) -> Result<Vec<PypiFile>> {
    let j = get_json(&format!("https://pypi.org/pypi/{name}/{version}/json"))?;
    Ok(serde_json::from_value(j["urls"].clone()).unwrap_or_default())
}

/// Finds a Windows wheel for `name==version`; if that release has none, the nearest newer
/// final release that has one.
fn resolve(name: &str, version: &str, cp: &str) -> Result<Option<Resolved>> {
    let mk = |v: &str, f: &PypiFile| Resolved {
        name: name.to_string(),
        pinned: version.to_string(),
        version: v.to_string(),
        filename: f.filename.clone(),
        url: f.url.clone(),
        sha256: f.sha256().unwrap_or_default().to_ascii_lowercase(),
        size: f.size,
    };
    let files = pypi_files(name, version).with_context(|| format!("{name} {version} wurde auf PyPI nicht gefunden"))?;
    if let Some(f) = select_wheel(&files, cp) {
        return Ok(Some(mk(version, f)));
    }
    let j = get_json(&format!("https://pypi.org/pypi/{name}/json"))?;
    let mut newer: Vec<(String, Vec<PypiFile>)> = j["releases"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(v, _)| is_final_release(v) && version_cmp(v, version).is_gt())
        .map(|(v, files)| (v.clone(), serde_json::from_value(files.clone()).unwrap_or_default()))
        .collect();
    newer.sort_by(|a, b| version_cmp(&a.0, &b.0));
    for (v, files) in &newer {
        if let Some(f) = select_wheel(files, cp) {
            return Ok(Some(mk(v, f)));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// What was installed (`brain.json` in the install dir).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrainInfo {
    pub app_name: String,
    pub package: String,
    pub package_version: String,
    /// python.exe relative to the install dir.
    pub python: PathBuf,
    pub python_version: String,
    pub bundled_python: String,
    pub wheels: Vec<Resolved>,
    /// Dependencies left out because they are macOS-only.
    pub skipped: Vec<String>,
    /// Human-readable notes (German) about substitutions.
    pub notes: Vec<String>,
    pub downloaded_bytes: u64,
    /// Pure-Python distributions copied from the Mac bundle ("name version").
    #[serde(default)]
    pub copied: Vec<String>,
    /// Native packages without a Windows build ("name version"): "nicht verfügbar unter Windows".
    #[serde(default)]
    pub unavailable: Vec<String>,
}

pub fn read_info(install_dir: &Path) -> Result<BrainInfo> {
    let text = fs::read_to_string(install_dir.join(BRAIN_INFO))
        .with_context(|| format!("{} fehlt – ist das eine Machdock-Installation?", install_dir.join(BRAIN_INFO).display()))?;
    serde_json::from_str(&text).context("brain.json ist beschädigt")
}

/// One `Requires-Dist` value split into (normalised name, `==` pin, marker without spaces).
pub fn parse_requirement(spec: &str) -> (String, Option<String>, String) {
    let (req, marker) = spec.split_once(';').map(|(a, b)| (a, b.trim())).unwrap_or((spec, ""));
    let req = req.trim();
    let name_end = req.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))).unwrap_or(req.len());
    let name = normalize_name(&req[..name_end]);
    let rest = req[name_end..].trim();
    // skip extras: name[extra]==1
    let rest = rest.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(_, r)| r.trim()).unwrap_or(rest);
    let rest = rest.trim_start_matches('(').trim_end_matches(')').trim();
    let pin = rest.strip_prefix("==").map(|v| v.trim().to_string()).filter(|v| valid_version(v));
    (name, pin, marker.replace('\'', "\"").replace(' ', ""))
}

fn marker_darwin(m: &str) -> bool {
    m.contains("sys_platform==\"darwin\"") || m.contains("platform_system==\"Darwin\"")
}

fn marker_windows(m: &str) -> bool {
    m.contains("sys_platform==\"win32\"") || m.contains("platform_system==\"Windows\"") || m.contains("os_name==\"nt\"")
}

/// Whether the `python_version` conditions of a marker hold for `minor` ("3.13").
/// Markers with `or` are accepted as they are.
fn python_marker_ok(marker: &str, minor: Option<&str>) -> bool {
    let Some(minor) = minor else { return true };
    if marker.contains("\"or") || marker.contains(")or") {
        return true;
    }
    marker.split("python_version").skip(1).all(|rest| {
        let op: String = rest.chars().take_while(|c| matches!(c, '<' | '>' | '=' | '!')).collect();
        let Some(v) = rest[op.len()..].strip_prefix('"').and_then(|r| r.split('"').next()) else { return true };
        let o = version_cmp(minor, v);
        match op.as_str() {
            "<" => o.is_lt(),
            "<=" => o.is_le(),
            ">" => o.is_gt(),
            ">=" => o.is_ge(),
            "==" => o.is_eq(),
            "!=" => o.is_ne(),
            _ => true,
        }
    })
}

/// Which requirements of the bundled distributions only apply to macOS, and which extra
/// ones Windows needs: (darwin-only names, windows-only (name, pin)).
pub fn platform_split(dists: &[PyDist], minor: Option<&str>) -> (Vec<String>, Vec<(String, Option<String>)>) {
    let mut darwin = std::collections::BTreeSet::new();
    let mut unconditional = std::collections::BTreeSet::new();
    let mut windows: Vec<(String, Option<String>)> = Vec::new();
    for d in dists {
        for r in &d.requires {
            let (name, pin, marker) = parse_requirement(r);
            if marker.contains("extra==") || !python_marker_ok(&marker, minor) {
                continue;
            }
            if marker_darwin(&marker) {
                darwin.insert(name);
            } else if marker_windows(&marker) {
                if !windows.iter().any(|(n, _)| *n == name) {
                    windows.push((name, pin));
                }
            } else if !marker.contains("sys_platform==\"linux\"") {
                unconditional.insert(name);
            }
        }
    }
    (darwin.difference(&unconditional).cloned().collect(), windows)
}

fn is_macos_only(norm: &str, darwin_only: &[String]) -> bool {
    darwin_only.iter().any(|d| d == norm) || norm.starts_with("pyobjc")
}

/// Whether a pure distribution's sources are really in the bundle (not only .pyc files).
fn dist_has_sources(d: &PyDist) -> bool {
    let Some(site) = d.meta_dir.parent() else { return false };
    let record = fs::read_to_string(d.meta_dir.join("RECORD")).unwrap_or_default();
    let py: Vec<&str> = record.lines().filter_map(|l| l.split(',').next()).filter(|p| p.ends_with(".py") && !p.starts_with("..")).collect();
    if !py.is_empty() {
        return py.iter().take(20).all(|p| site.join(p).is_file());
    }
    d.top_level.iter().any(|t| site.join(format!("{t}.py")).is_file() || site.join(t).join("__init__.py").is_file())
}

/// Copies a pure distribution (files listed in RECORD, or its top-level packages) into `site`.
fn copy_dist(d: &PyDist, site: &Path) -> Result<()> {
    let src = d.meta_dir.parent().ok_or_else(|| anyhow!("Ungültiger Paketpfad"))?;
    let record = fs::read_to_string(d.meta_dir.join("RECORD")).unwrap_or_default();
    let mut n = 0;
    for line in record.lines() {
        let rel = line.split(',').next().unwrap_or("").replace('\\', "/");
        let lower = rel.to_ascii_lowercase();
        if rel.is_empty() || rel.starts_with('/') || rel.split('/').any(|c| c == ".." || c == "__pycache__") || lower.ends_with(".pyc") {
            continue;
        }
        let from = src.join(&rel);
        if !from.is_file() {
            continue;
        }
        let to = site.join(&rel);
        if let Some(p) = to.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(&from, &to).with_context(|| format!("Kopieren fehlgeschlagen: {}", from.display()))?;
        n += 1;
    }
    if n == 0 {
        for t in &d.top_level {
            let dir = src.join(t);
            let file = src.join(format!("{t}.py"));
            if dir.is_dir() {
                copy_python_tree(&dir, &site.join(t))?;
            } else if file.is_file() {
                fs::copy(&file, site.join(format!("{t}.py")))?;
            }
        }
        copy_python_tree(&d.meta_dir, &site.join(file_name(&d.meta_dir)))?;
    }
    Ok(())
}

/// Whether an error is PyPI's "not found".
fn is_not_found(e: &anyhow::Error) -> bool {
    e.chain().any(|c| matches!(c.downcast_ref::<ureq::Error>(), Some(ureq::Error::StatusCode(404))))
}

/// Newest final release of `name` on PyPI.
fn latest_release(name: &str) -> Result<String> {
    let j = get_json(&format!("https://pypi.org/pypi/{name}/json"))?;
    j["info"]["version"].as_str().map(str::to_string).ok_or_else(|| anyhow!("PyPI nennt keine Version für {name}"))
}

/// Brain manifest bundles (Freefall): the manifest is one more source of pins; the
/// distributions themselves are read from the bundled site-packages.
pub fn install(app_name: &str, brain: &Path, m: &BrainManifest, staging: &Path, cache: &Path, progress: &dyn Fn(Progress)) -> Result<BrainInfo> {
    let site_src = bundled_site_packages(brain, m).ok_or_else(|| anyhow!("Im Bundle fehlen die Python-Pakete (site-packages)."))?;
    let mut core = PythonCore { packager: "Manifest".into(), version: Some(m.python.clone()), site_dirs: vec![site_src.clone()], ..Default::default() };
    for e in fs::read_dir(&site_src).context("site-packages nicht lesbar")?.flatten() {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        if n.ends_with(".dist-info") && let Some(d) = crate::bundle::read_dist(&e.path()) {
            core.dists.push(d);
        }
    }
    let have: Vec<String> = core.dists.iter().map(|d| normalize_name(&d.name)).collect();
    core.pins = m.dependencies.iter().filter(|d| !have.contains(&normalize_name(&d.name))).map(|d| (d.name.clone(), d.version.clone())).collect();
    let probe = format!("import {pkg}, {pkg}.server; print({pkg}.__name__)", pkg = m.package);
    let opts = CoreOptions { package: m.package.clone(), package_version: m.package_version.clone(), probe: Some(probe), strict: true, full_python: false };
    install_core(app_name, &core, &opts, staging, cache, progress)
}

/// What `install_core` should treat as the app itself.
pub struct CoreOptions {
    /// Import name of the app's main package (shown in brain.json).
    pub package: String,
    pub package_version: String,
    /// Python code run after installing; `None` = no check.
    pub probe: Option<String>,
    /// Fail if the probe fails (Freefall) instead of only noting it.
    pub strict: bool,
    /// Use the full CPython build instead of the embeddable one (apps with their own windows).
    pub full_python: bool,
}

/// Installs any embedded Python app into `staging`: python.org CPython for Windows,
/// native packages as Windows wheels from PyPI (SHA-256 checked), pure-Python packages and
/// the app's own code copied from the bundle, macOS-only packages left out.
pub fn install_core(app_name: &str, core: &PythonCore, opts: &CoreOptions, staging: &Path, cache: &Path, progress: &dyn Fn(Progress)) -> Result<BrainInfo> {
    let mut notes = Vec::new();
    let bundled = core.version.clone().unwrap_or_default();
    let minor = match core.minor() {
        Some(m) => m,
        None => {
            notes.push("Python-Version des Mac-Bundles unbekannt – Python 3.13 wird verwendet".into());
            "3.13".to_string()
        }
    };
    let cp = format!("cp{}", minor.replace('.', ""));
    let wheels_cache = cache.join("wheels");
    fs::create_dir_all(&wheels_cache).context("Cache-Ordner konnte nicht angelegt werden")?;
    let mut downloaded = 0u64;

    // 1. CPython for Windows (embeddable package) from python.org.
    progress(Progress::Status(format!("Python {minor} für Windows wird gesucht …")));
    progress(Progress::Fraction(0.01));
    let py_version = newest_python(&minor)?;
    if py_version != bundled && !bundled.is_empty() {
        notes.push(format!("Python {py_version} (python.org) statt {bundled} (im Mac-Bundle)"));
    }
    let (zip_name, url, sha) = if opts.full_python {
        let (url, sha) = full_python(&minor, &py_version)?;
        (format!("python-{py_version}-amd64.zip"), url, sha)
    } else {
        let name = format!("python-{py_version}-embed-amd64.zip");
        let sha = python_org_sha256(&py_version, &name)?;
        let url = format!("https://www.python.org/ftp/python/{py_version}/{name}");
        (name, url, sha)
    };
    let zip_path = cache.join(&zip_name);
    progress(Progress::Status(format!("Python {py_version} wird heruntergeladen …")));
    downloaded += fetch_verified(&url, &sha, &zip_path, &|d, t| {
        if let Some(t) = t.filter(|t| *t > 0) {
            progress(Progress::Fraction(0.02 + 0.08 * d as f32 / t as f32));
        }
    })?;
    let home = staging.join("python");
    progress(Progress::Status("Python wird entpackt …".into()));
    {
        let f = fs::File::open(&zip_path)?;
        let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).context("Python-Archiv ist beschädigt")?;
        z.extract(&home).context("Python konnte nicht entpackt werden")?;
    }
    let site = home.join("Lib").join("site-packages");
    fs::create_dir_all(&site)?;
    if opts.full_python {
        // The full build has the normal search path; only Machdock's overlay is added.
        fs::write(site.join("machdock.pth"), format!("..\\..\\..\\{OVERLAY_DIR}\n"))?;
    } else {
        write_pth(&home, &cp)?;
    }

    // 2. Sort the bundled distributions: copy (pure), download (native), skip (macOS-only).
    let (darwin_only, windows_extra) = platform_split(&core.dists, Some(&minor));
    let primary = normalize_name(&opts.package);
    let mut skipped = Vec::new();
    let mut to_copy: Vec<&PyDist> = Vec::new();
    let mut wanted: Vec<(String, String)> = Vec::new();
    for d in &core.dists {
        let norm = normalize_name(&d.name);
        if is_macos_only(&norm, &darwin_only) && norm != primary {
            skipped.push(d.name.clone());
        } else if d.pure && dist_has_sources(d) {
            to_copy.push(d);
        } else {
            wanted.push((d.name.clone(), d.version.clone()));
        }
    }
    for (name, ver) in &core.pins {
        let norm = normalize_name(name);
        if is_macos_only(&norm, &darwin_only) {
            skipped.push(name.clone());
        } else if !wanted.iter().any(|(n, _)| normalize_name(n) == norm) {
            wanted.push((name.clone(), ver.clone()));
        }
    }
    let present = |n: &str| core.dists.iter().any(|d| normalize_name(&d.name) == n) || wanted.iter().any(|(w, _)| normalize_name(w) == n);
    let mut extras = Vec::new();
    for (name, pin) in &windows_extra {
        if present(name) {
            continue;
        }
        let ver = match pin {
            Some(v) => v.clone(),
            None => latest_release(name).with_context(|| format!("{name} wurde auf PyPI nicht gefunden"))?,
        };
        notes.push(format!("{name} {ver} ergänzt (nur unter Windows nötig)"));
        extras.push((name.clone(), ver));
    }
    wanted.extend(extras);

    // 3. Resolve on PyPI.
    let mut resolved = Vec::new();
    let mut unavailable = Vec::new();
    for (i, (name, ver)) in wanted.iter().enumerate() {
        progress(Progress::Status(format!("Pakete werden gesucht: {name} ({}/{}) …", i + 1, wanted.len())));
        progress(Progress::Fraction(0.10 + 0.15 * i as f32 / wanted.len().max(1) as f32));
        let r = match resolve(name, ver, &cp) {
            Ok(r) => r,
            Err(e) if is_not_found(&e) => None,
            Err(e) => return Err(e),
        };
        match r {
            Some(r) => {
                if r.version != *ver {
                    notes.push(format!("{name} {} statt {ver} (für {ver} gibt es kein Windows-Paket)", r.version));
                }
                resolved.push(r);
            }
            None if normalize_name(name) == primary => {
                bail!("Für „{name} {ver}“ gibt es auf PyPI kein Windows-Paket. Die App kann daher nicht installiert werden.")
            }
            None => unavailable.push(format!("{name} {ver}")),
        }
    }
    if !unavailable.is_empty() {
        notes.push(format!("Nicht verfügbar unter Windows: {}", unavailable.join(", ")));
    }

    // 4. Download + verify + unpack.
    let total: u64 = resolved.iter().map(|r| r.size.max(1)).sum::<u64>().max(1);
    let mut done = 0u64;
    for (i, r) in resolved.iter().enumerate() {
        progress(Progress::Status(format!("Lade {} {} ({}/{}) …", r.name, r.version, i + 1, resolved.len())));
        if !r.filename.ends_with(".whl") || r.filename.contains(['/', '\\']) || r.filename.contains("..") {
            bail!("Ungültiger Wheel-Name: {}", r.filename);
        }
        let dest = wheels_cache.join(&r.filename);
        let base = done;
        downloaded += fetch_verified(&r.url, &r.sha256, &dest, &|d, _| {
            progress(Progress::Fraction(0.25 + 0.6 * (base + d).min(total) as f32 / total as f32));
        })
        .with_context(|| format!("{} {} konnte nicht geladen werden", r.name, r.version))?;
        done += r.size.max(1);
        extract_wheel(&dest, &home).with_context(|| format!("{} konnte nicht entpackt werden", r.filename))?;
    }

    // 5. Pure-Python packages and the app's own code from the bundle (native Mac binaries dropped).
    progress(Progress::Status(format!("{} wird kopiert …", opts.package)));
    progress(Progress::Fraction(0.87));
    let mut copied = Vec::new();
    for d in &to_copy {
        copy_dist(d, &site).with_context(|| format!("{} konnte nicht kopiert werden", d.name))?;
        copied.push(format!("{} {}", d.name, d.version));
    }
    for o in &core.orphans {
        let to = site.join(file_name(o));
        if o.is_dir() {
            copy_python_tree(o, &to)?;
        } else {
            fs::copy(o, &to).with_context(|| format!("Kopieren fehlgeschlagen: {}", o.display()))?;
        }
    }

    // 6. Machdock's overlay (helpers + minimal compatibility shims).
    write_overlay(&staging.join(OVERLAY_DIR))?;

    // 7. Smoke test: the app's package imports on Windows.
    if let Some(probe) = &opts.probe {
        progress(Progress::Status("Python-Umgebung wird geprüft …".into()));
        progress(Progress::Fraction(0.93));
        let out = Command::new(home.join("python.exe"))
            .args(["-c", probe])
            .current_dir(staging)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .context("Python konnte nicht gestartet werden")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let tail: Vec<&str> = err.lines().rev().take(8).collect();
            let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
            if opts.strict {
                bail!("{} lässt sich unter Windows nicht laden:\n{tail}", opts.package);
            }
            notes.push(format!("Achtung: {} lässt sich unter Windows nicht vollständig laden ({})", opts.package, tail.lines().last().unwrap_or("").trim()));
        }
    }

    let info = BrainInfo {
        app_name: app_name.to_string(),
        package: opts.package.clone(),
        package_version: opts.package_version.clone(),
        python: PathBuf::from("python").join("python.exe"),
        python_version: py_version,
        bundled_python: bundled,
        wheels: resolved,
        skipped,
        notes,
        downloaded_bytes: downloaded,
        copied,
        unavailable,
    };
    fs::write(staging.join(BRAIN_INFO), serde_json::to_string_pretty(&info)?).context("brain.json konnte nicht geschrieben werden")?;
    Ok(info)
}

/// The embeddable package ignores PYTHONPATH and only uses its `._pth` file: add
/// site-packages and Machdock's overlay, and turn on `site` (needed for .pth files, e.g. pywin32).
fn write_pth(home: &Path, cp: &str) -> Result<()> {
    let num = cp.trim_start_matches("cp");
    let pth = home.join(format!("python{num}._pth"));
    let text = format!("python{num}.zip\n.\nLib\\site-packages\n..\\{OVERLAY_DIR}\nimport site\n");
    fs::write(&pth, text).with_context(|| format!("{} konnte nicht geschrieben werden", pth.display()))
}

/// Copies Python sources, leaving out caches and native macOS binaries.
fn copy_python_tree(src: &Path, dst: &Path) -> Result<()> {
    for e in walkdir::WalkDir::new(src).into_iter().filter_entry(|e| e.file_name() != "__pycache__") {
        let e = e?;
        let rel = e.path().strip_prefix(src)?;
        let target = dst.join(rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        let lower = file_name(e.path()).to_ascii_lowercase();
        // Legacy `name.pyc` without a source next to it is the code itself.
        let cached = lower.ends_with(".pyc") && e.path().with_extension("py").is_file();
        if lower.ends_with(".so") || lower.ends_with(".dylib") || cached {
            continue;
        }
        if let Some(p) = target.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(e.path(), &target).with_context(|| format!("Kopieren fehlgeschlagen: {}", e.path().display()))?;
    }
    Ok(())
}

pub const ACTOR_PY: &str = include_str!("pybrain/machdock_actor.py");
pub const SITECUSTOMIZE_PY: &str = include_str!("pybrain/sitecustomize.py");

fn write_overlay(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("machdock_actor.py"), ACTOR_PY)?;
    fs::write(dir.join("sitecustomize.py"), SITECUSTOMIZE_PY)?;
    fs::write(
        dir.join("README.txt"),
        "Von Machdock ergänzt (nicht Teil der Mac-App):\n\
         machdock_actor.py  – führt Maus/Tastatur-Befehle mit dem Windows-Backend der App aus\n\
         sitecustomize.py – kleine Kompatibilitätsanpassungen für Windows\n",
    )?;
    Ok(())
}

/// Rewrites the overlay of an existing install (after a Machdock update).
pub fn refresh_overlay(install_dir: &Path) {
    let _ = write_overlay(&install_dir.join(OVERLAY_DIR));
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
      "runtime": {"python": "3.13.18", "release": "20261124"},
      "python": "python/bin/python3",
      "freefall": {"version": "0.3.0", "commit": "abc"},
      "dependencies": [
        {"name": "anyio", "version": "4.16.0", "sha256": "c66a"},
        {"name": "pyobjc-core", "version": "13.1"},
        {"name": "rpds-py", "version": "2026.9.1"}
      ]
    }"#;

    #[test]
    fn manifest_parsing() {
        let m = parse_manifest(MANIFEST).unwrap();
        assert_eq!(m.python, "3.13.18");
        assert_eq!(m.python_minor(), "3.13");
        assert_eq!(m.cp_tag(), "cp313");
        assert_eq!(m.package, "freefall");
        assert_eq!(m.package_version, "0.3.0");
        assert_eq!(m.dependencies.len(), 3);
        assert_eq!(m.dependencies[0].sha256.as_deref(), Some("c66a"));
        assert!(parse_manifest(r#"{"runtime":{"python":"3.x"},"p":{"version":"1"}}"#).is_err());
        assert!(parse_manifest(r#"{"runtime":{"python":"3.13.1"},"../x":{"version":"1"}}"#).is_err());
        assert!(parse_manifest(r#"{"runtime":{"python":"3.13.1"},"p":{"version":"1"},"dependencies":[{"name":"a b","version":"1"}]}"#).is_err());
    }

    #[test]
    fn names() {
        assert_eq!(normalize_name("Pyobjc_Framework.Cocoa"), "pyobjc-framework-cocoa");
        assert_eq!(normalize_name("rpds-py"), "rpds-py");
    }

    #[test]
    fn requires_dist_markers() {
        let meta = "Name: freefall\nRequires-Dist: mcp==1.30.0\nRequires-Dist: pywin32==312; sys_platform == \"win32\"\n\
                    Requires-Dist: pyobjc-framework-Cocoa==13.1; sys_platform == \"darwin\"\n\
                    Requires-Dist: sounddevice==0.5.6; extra == \"voice\"\n\nRequires-Dist: ignored==1; sys_platform == \"darwin\"\n";
        let p = platform_deps(meta);
        assert_eq!(p.darwin_only, vec!["pyobjc-framework-cocoa".to_string()]);
        assert_eq!(p.windows_only, vec![("pywin32".to_string(), "312".to_string())]);
    }

    #[test]
    fn requirement_parsing_and_platform_split() {
        assert_eq!(parse_requirement("pywin32==312; sys_platform == 'win32'"), ("pywin32".into(), Some("312".into()), "sys_platform==\"win32\"".into()));
        assert_eq!(parse_requirement("Click[extra] (==8.1)").0, "click");
        assert_eq!(parse_requirement("Click[extra] (==8.1)").1.as_deref(), Some("8.1"));
        let d = |reqs: &[&str]| PyDist { name: "x".into(), version: "1".into(), requires: reqs.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let dists = vec![
            d(&["pyobjc-framework-Quartz>=10; sys_platform == \"darwin\"", "colorama; platform_system == \"Windows\"", "appnope; sys_platform == \"darwin\""]),
            d(&["appnope>=0.1", "tzdata==2026.1; sys_platform == \"win32\"", "pyreadline; sys_platform == \"win32\" and python_version < \"3.8\"", "sounddevice; extra == \"voice\" and sys_platform == \"win32\""]),
        ];
        let (darwin, win) = platform_split(&dists, Some("3.13"));
        assert_eq!(darwin, vec!["pyobjc-framework-quartz".to_string()]);
        assert_eq!(win, vec![("colorama".to_string(), None), ("tzdata".to_string(), Some("2026.1".to_string()))]);
        assert!(is_macos_only("pyobjc-core", &[]));
    }

    #[test]
    fn pure_dist_copy() {
        let dir = std::env::temp_dir().join(format!("machdock-copydist-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(src.join("demo").join("__pycache__")).unwrap();
        fs::create_dir_all(src.join("demo-1.0.dist-info")).unwrap();
        fs::write(src.join("demo").join("__init__.py"), "x=1").unwrap();
        fs::write(src.join("demo").join("__pycache__").join("a.pyc"), "c").unwrap();
        fs::write(src.join("demo.pth"), "import demo").unwrap();
        fs::write(src.join("demo-1.0.dist-info").join("METADATA"), "Name: demo\nVersion: 1.0\n").unwrap();
        fs::write(src.join("demo-1.0.dist-info").join("RECORD"), "demo/__init__.py,,\ndemo/__pycache__/a.pyc,,\ndemo.pth,,\n../../../bin/demo,,\ndemo-1.0.dist-info/METADATA,,\n").unwrap();
        let d = crate::bundle::read_dist(&src.join("demo-1.0.dist-info")).unwrap();
        assert!(d.pure && dist_has_sources(&d));
        let site = dir.join("site");
        copy_dist(&d, &site).unwrap();
        assert!(site.join("demo").join("__init__.py").is_file());
        assert!(site.join("demo.pth").is_file());
        assert!(site.join("demo-1.0.dist-info").join("METADATA").is_file());
        assert!(!site.join("demo").join("__pycache__").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wheel_scores() {
        let cp = "cp313";
        assert_eq!(wheel_score("numpy-2.5.5-cp313-cp313-win_amd64.whl", cp), 4);
        assert_eq!(wheel_score("cryptography-51.0.1-cp311-abi3-win_amd64.whl", cp), 3);
        assert_eq!(wheel_score("cryptography-51.0.1-cp314-abi3-win_amd64.whl", cp), 0);
        assert_eq!(wheel_score("foo-1.0-py3-none-win_amd64.whl", cp), 2);
        assert_eq!(wheel_score("anyio-4.16.0-py3-none-any.whl", cp), 1);
        assert_eq!(wheel_score("coloredlogs-15.0.1-py2.py3-none-any.whl", cp), 1);
        assert_eq!(wheel_score("numpy-2.5.5-cp313-cp313-macosx_11_0_arm64.whl", cp), 0);
        assert_eq!(wheel_score("numpy-2.5.5-cp312-cp312-win_amd64.whl", cp), 0);
        assert_eq!(wheel_score("numpy-2.5.5-cp313-cp313-win32.whl", cp), 0);
        assert_eq!(wheel_score("x-1-1build-cp313-cp313-win_amd64.whl", cp), 4);
        assert_eq!(wheel_score("not-a-wheel.tar.gz", cp), 0);
    }

    fn file(name: &str) -> PypiFile {
        PypiFile {
            filename: name.into(),
            url: format!("https://files.pythonhosted.org/{name}"),
            packagetype: if name.ends_with(".whl") { "bdist_wheel".into() } else { "sdist".into() },
            size: 1,
            yanked: false,
            digests: [("sha256".to_string(), "a".repeat(64))].into_iter().collect(),
        }
    }

    #[test]
    fn wheel_selection() {
        let files = vec![
            file("protobuf-7.37.0.tar.gz"),
            file("protobuf-7.37.0-py3-none-any.whl"),
            file("protobuf-7.37.0-cp310-abi3-win_amd64.whl"),
            file("protobuf-7.37.0-cp310-abi3-macosx_10_9_universal2.whl"),
        ];
        assert_eq!(select_wheel(&files, "cp313").unwrap().filename, "protobuf-7.37.0-cp310-abi3-win_amd64.whl");
        let mac_only = vec![file("pyobjc_core-13.1-cp313-cp313-macosx_10_13_universal2.whl"), file("pyobjc_core-13.1.tar.gz")];
        assert!(select_wheel(&mac_only, "cp313").is_none());
        let mut bad_hash = file("a-1-py3-none-any.whl");
        bad_hash.digests.clear();
        assert!(select_wheel(&[bad_hash], "cp313").is_none());
    }

    #[test]
    fn wheel_targets() {
        let t = |s: &str| wheel_target(Path::new(s)).map(|p| p.to_string_lossy().replace('\\', "/"));
        assert_eq!(t("anyio/__init__.py").as_deref(), Some("Lib/site-packages/anyio/__init__.py"));
        assert_eq!(t("pywin32-312.data/purelib/win32/x.pyd").as_deref(), Some("Lib/site-packages/win32/x.pyd"));
        assert_eq!(t("foo-1.data/platlib/foo.pyd").as_deref(), Some("Lib/site-packages/foo.pyd"));
        assert_eq!(t("foo-1.data/scripts/foo.py").as_deref(), Some("Scripts/foo.py"));
        assert_eq!(t("foo-1.data/data/share/x").as_deref(), Some("share/x"));
        assert_eq!(t("foo-1.data/headers/x.h"), None);
    }

    #[test]
    fn wheel_extraction() {
        let dir = std::env::temp_dir().join(format!("machdock-wheel-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let whl = dir.join("demo-1.0-py3-none-any.whl");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&whl).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            for (name, body) in [
                ("demo/__init__.py", "x = 1\n"),
                ("demo-1.0.dist-info/METADATA", "Name: demo\n"),
                ("demo-1.0.data/platlib/demo_ext.pyd", "bin"),
                ("demo-1.0.data/headers/demo.h", "h"),
                ("../evil.py", "no"),
            ] {
                z.start_file(name, o).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        let home = dir.join("home");
        let n = extract_wheel(&whl, &home).unwrap();
        assert_eq!(n, 3);
        let sp = home.join("Lib").join("site-packages");
        assert_eq!(fs::read_to_string(sp.join("demo").join("__init__.py")).unwrap(), "x = 1\n");
        assert!(sp.join("demo-1.0.dist-info").join("METADATA").is_file());
        assert!(sp.join("demo_ext.pyd").is_file());
        assert!(!dir.join("evil.py").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions() {
        assert!(version_cmp("1.10", "1.9").is_gt());
        assert!(version_cmp("2026.9.1", "2026.9.1").is_eq());
        assert!(is_final_release("3.13.17"));
        assert!(!is_final_release("3.16.0a3"));
    }

    #[test]
    fn detects_freefall_bundle() {
        // Optional: MACHDOCK_FREEFALL_APP=<path to Freefall.app>
        let Some(app) = std::env::var_os("MACHDOCK_FREEFALL_APP").map(PathBuf::from) else { return };
        let (brain, m) = detect(&app.join("Contents").join("Resources")).expect("no brain detected");
        assert!(brain.ends_with("brain"));
        assert_eq!(m.package, "freefall");
        assert!(m.dependencies.len() > 40);
    }

    /// Opt-in: MACHDOCK_BRAIN_INTEGRATION=1 and MACHDOCK_FREEFALL_APP=<Freefall.app>.
    /// Installs into a temp dir (downloads ~100 MB) and runs `freefall doctor`.
    #[test]
    fn integration_install_and_doctor() {
        if std::env::var_os("MACHDOCK_BRAIN_INTEGRATION").is_none() {
            return;
        }
        let app = PathBuf::from(std::env::var_os("MACHDOCK_FREEFALL_APP").expect("MACHDOCK_FREEFALL_APP"));
        let (brain, m) = detect(&app.join("Contents").join("Resources")).expect("no brain");
        let dir = std::env::temp_dir().join("machdock-brain-it");
        let _ = fs::remove_dir_all(dir.join("app"));
        let staging = dir.join("app");
        fs::create_dir_all(&staging).unwrap();
        let info = install("Freefall", &brain, &m, &staging, &dir.join("cache"), &|p| eprintln!("{p:?}")).unwrap();
        eprintln!("notes: {:?}\nskipped: {:?}\ndownloaded: {} bytes", info.notes, info.skipped, info.downloaded_bytes);
        let out = Command::new(staging.join(&info.python))
            .args(["-m", "freefall", "doctor"])
            .current_dir(&staging)
            .env("PYTHONIOENCODING", "utf-8")
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        eprintln!("{text}");
        assert!(!text.contains("Traceback"), "doctor crashed");
        assert!(text.to_lowercase().contains("key") || text.to_lowercase().contains("provider"));
    }
}
