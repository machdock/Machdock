//! Generic scan of a bundle's `Contents/` for embedded runtimes and app cores:
//! Python (standalone CPython, PyInstaller, py2app, Briefcase, manifests), Node.js,
//! Java, .NET, cross-platform UI frameworks and Mach-O helper programs.
//!
//! The scan only reads the bundle; it never runs anything. Its result decides whether a
//! "native" Mac app (Swift/AppKit shell, often arm64-only) has a portable core that Machdock
//! can run on Windows (`AppKind::CoreApp`).

use super::{child_ci, dict_str, file_name_lower, has_ext};
use crate::model::{DotnetCore, Entry, Helper, NodeCore, PyDist, PythonCore, RuntimeScan};
use plist::{Dictionary, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Entries visited by the scan walk (huge bundles stop early, the result stays useful).
const SCAN_LIMIT: usize = 300_000;
/// Bytes of the main executable searched for strings.
const EXE_STRINGS_LIMIT: u64 = 64 << 20;
/// Bytes of a helper program searched for language markers.
const HELPER_READ_LIMIT: u64 = 16 << 20;
const MAX_HELPERS: usize = 64;
const MAX_URLS: usize = 300;
/// Preferred subcommands of a CLI entry point that start a long-running app.
const SERVE_COMMANDS: &[&str] = &["serve", "server", "gui", "app", "ui", "web", "start", "run"];

/// Scans an app bundle. `dict` is its Info.plist, `exe` the main executable.
pub fn scan_runtimes(contents: &Path, dict: &Dictionary, app_name: &str, exe: Option<&Path>) -> RuntimeScan {
    let mut scan = RuntimeScan::default();
    let resources = child_ci(contents, "Resources").unwrap_or_else(|| contents.join("Resources"));
    let names = app_names(dict, app_name, exe);

    // --- main executable: UI technology + links --------------------------------
    let mut exe_urls = Vec::new();
    let mut launcher: Option<String> = None;
    // Dotted names in the executable, e.g. the module a Swift shell passes to `python -m`.
    let mut dotted: BTreeSet<String> = BTreeSet::new();
    if let Some(exe) = exe {
        if let Some(text) = read_script(exe) {
            launcher = Some(text);
        } else {
            let mut markers = HashSet::new();
            scan_strings(exe, EXE_STRINGS_LIMIT, 4, |s| {
                for (needle, label) in [
                    ("/SwiftUI.framework/", "SwiftUI"),
                    ("/AppKit.framework/", "AppKit"),
                    ("libswiftCore.dylib", "Swift"),
                    ("/usr/lib/libobjc.A.dylib", "Objective-C"),
                    ("tauri://", "Tauri"),
                    ("__TAURI", "Tauri"),
                    ("Go build ID", "Go"),
                    ("/rustc/", "Rust"),
                ] {
                    if s.contains(needle) {
                        markers.insert(label);
                    }
                }
                if s.len() < 80 && s.contains('.') && dotted.len() < 20_000 && is_module_path(s) {
                    dotted.insert(s.to_string());
                }
                if s.contains("github.com/") && exe_urls.len() < 50 {
                    exe_urls.extend(extract_urls(s));
                }
            });
            for label in ["SwiftUI", "AppKit", "Swift", "Go", "Rust"] {
                if markers.contains(label) {
                    scan.shell.push(label.to_string());
                }
            }
            if markers.contains("Objective-C") && !markers.contains("Swift") {
                scan.shell.push("Objective-C".into());
            }
            if markers.contains("Tauri") {
                scan.frameworks.push("Tauri".into());
            }
        }
    }

    // --- one walk over Contents ----------------------------------------------
    let mut w = Walk::default();
    walk_contents(contents, exe, &mut w);
    if !w.py_versions.is_empty() {
        w.shell_module = find_shell_module(&resources, &dotted);
        if let Some((dir, _)) = &w.shell_module
            && !w.site_dirs.contains(dir)
        {
            w.site_dirs.push(dir.clone());
        }
    }

    // --- frameworks ------------------------------------------------------------
    for (marker, label) in [
        ("qtcore", "Qt"),
        ("fluttermacos", "Flutter"),
        ("libwx_osx", "wxWidgets"),
        ("chromium embedded framework", "CEF (Chromium Embedded)"),
        ("libmono", "Mono"),
        ("libgtk", "GTK"),
    ] {
        if w.framework_names.iter().any(|n| n.contains(marker)) && !scan.frameworks.iter().any(|f| f == label) {
            scan.frameworks.push(label.to_string());
        }
    }

    scan.python = python_core(contents, &resources, dict, &names, launcher.as_deref(), &w);
    // A Swift shell draws the windows itself, whatever its Python core happens to import.
    // Tiny executables are only launchers, even when they link the Swift runtime (Thonny).
    let launcher_only = exe.and_then(|e| fs::metadata(e).ok()).is_some_and(|m| m.len() < 1 << 20);
    let swift_ui = scan.shell.iter().any(|s| s == "SwiftUI") || (!launcher_only && scan.shell.iter().any(|s| s == "Swift"));
    if let Some(p) = scan.python.as_mut()
        && (p.compiled_only || swift_ui)
    {
        p.gui = None;
    }
    scan.node = node_core(&resources, launcher.as_deref(), &w);
    scan.dotnet = dotnet_core(&w);
    scan.java = w.jars > 0;

    // --- helpers ---------------------------------------------------------------
    let skip: Vec<&Path> = scan.node.iter().filter_map(|n| n.node_binary.as_deref()).collect();
    for (i, h) in w.helpers.iter().filter(|h| !skip.contains(&h.as_path())).take(MAX_HELPERS).enumerate() {
        let rel = h.strip_prefix(contents.parent().unwrap_or(contents)).unwrap_or(h);
        let lang = if i < 20 { helper_lang(h) } else { "unbekannt".into() };
        scan.helpers.push(Helper { rel_path: rel.to_string_lossy().replace('\\', "/"), lang, archs: super::parse_macho(h) });
    }

    // --- links (open-source lookup) -------------------------------------------
    let mut urls = Vec::new();
    collect_plist_urls(&Value::Dictionary(dict.clone()), &mut urls);
    urls.extend(exe_urls);
    for f in &w.text_files {
        if let Ok(file) = File::open(f) {
            let mut buf = Vec::new();
            let _ = file.take(2 << 20).read_to_end(&mut buf);
            urls.extend(extract_urls(&String::from_utf8_lossy(&buf)));
        }
        if urls.len() > MAX_URLS {
            break;
        }
    }
    let mut seen = HashSet::new();
    urls.retain(|u| seen.insert(u.clone()));
    urls.truncate(MAX_URLS);
    scan.urls = urls;
    scan
}

// ---------------------------------------------------------------------------
// Walk
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Walk {
    /// site-packages / app_packages / Briefcase app folders.
    site_dirs: Vec<PathBuf>,
    /// "3.13" from lib/python3.13, Python.framework/Versions/3.13, libpython3.13.dylib.
    py_versions: BTreeSet<String>,
    pyinstaller: bool,
    py2app_boot: Option<PathBuf>,
    pyvenv_cfg: Option<PathBuf>,
    requirements: Vec<PathBuf>,
    node_binaries: Vec<PathBuf>,
    package_jsons: Vec<PathBuf>,
    runtimeconfigs: Vec<PathBuf>,
    dll_names: Vec<String>,
    coreclr: bool,
    jars: usize,
    framework_names: Vec<String>,
    helpers: Vec<PathBuf>,
    text_files: Vec<PathBuf>,
    /// (folder on the import path, module) named in the Mac executable.
    shell_module: Option<(PathBuf, String)>,
}

fn walk_contents(contents: &Path, exe: Option<&Path>, w: &mut Walk) {
    let mut it = WalkDir::new(contents).max_depth(12).follow_links(false).into_iter();
    let mut n = 0usize;
    while let Some(entry) = it.next() {
        n += 1;
        if n > SCAN_LIMIT {
            break;
        }
        let Ok(e) = entry else { continue };
        let path = e.path();
        let name = file_name_lower(path);
        let depth = e.depth();
        if e.file_type().is_dir() {
            if name.ends_with(".framework") {
                w.framework_names.push(name.clone());
            }
            match name.as_str() {
                "site-packages" | "app_packages" => {
                    w.site_dirs.push(path.to_path_buf());
                    it.skip_current_dir();
                    continue;
                }
                "node_modules" | "__pycache__" | "lib-dynload" | "headers" | ".git" | "_codesignature" => {
                    it.skip_current_dir();
                    continue;
                }
                _ => {}
            }
            // `pip install --target <dir>`: packages outside a site-packages folder.
            if name.ends_with(".dist-info")
                && let Some(p) = path.parent()
                && !w.site_dirs.iter().any(|s| s == p)
            {
                w.site_dirs.push(p.to_path_buf());
            }
            if name.ends_with(".lproj") || name.ends_with(".dist-info") || name.ends_with(".nib") || name.ends_with(".xcassets") {
                it.skip_current_dir();
                continue;
            }
            // lib/python3.X (POSIX layout) and Python.framework/Versions/3.X
            let parent = path.parent().map(file_name_lower).unwrap_or_default();
            if let Some(v) = name.strip_prefix("python").filter(|v| is_py_minor(v))
                && parent == "lib"
            {
                w.py_versions.insert(v.to_string());
            }
            if parent == "versions" && is_py_minor(&name) && path.to_string_lossy().to_lowercase().contains("python.framework") {
                w.py_versions.insert(name.clone());
            }
            // Briefcase keeps the app's code in Resources/app.
            if name == "app" && parent == "resources" && contains_python(path) {
                w.site_dirs.push(path.to_path_buf());
                it.skip_current_dir();
            }
            continue;
        }
        if !e.file_type().is_file() {
            continue;
        }
        if name.ends_with(".dylib") || name.ends_with(".so") {
            w.framework_names.push(name.clone());
            if let Some(v) = name.strip_prefix("libpython").and_then(|r| r.split(".dylib").next()).filter(|v| is_py_minor(v)) {
                w.py_versions.insert(v.to_string());
            }
            if name == "libcoreclr.dylib" {
                w.coreclr = true;
            }
            continue;
        }
        match name.as_str() {
            "base_library.zip" => w.pyinstaller = true,
            "__boot__.py" => w.py2app_boot = Some(path.to_path_buf()),
            "pyvenv.cfg" => w.pyvenv_cfg = Some(path.to_path_buf()),
            "package.json" if depth <= 6 => w.package_jsons.push(path.to_path_buf()),
            "node" => {
                if super::is_macho(path) {
                    w.node_binaries.push(path.to_path_buf());
                }
                continue;
            }
            _ => {}
        }
        if name.starts_with("requirements") && name.ends_with(".txt") && depth <= 5 {
            w.requirements.push(path.to_path_buf());
        }
        if name.ends_with(".runtimeconfig.json") {
            w.runtimeconfigs.push(path.to_path_buf());
        }
        if name.ends_with(".dll") && depth <= 4 {
            w.dll_names.push(name.clone());
        }
        if name.ends_with(".jar") {
            w.jars += 1;
        }
        // Python executables of an embedded interpreter are not "helpers".
        let in_python_home = name.starts_with("python")
            || path.parent().is_some_and(|p| file_name_lower(p) == "bin" && path.to_string_lossy().to_lowercase().contains("python"));
        if path.extension().is_none() && Some(path) != exe && !in_python_home && w.helpers.len() < 4 * MAX_HELPERS {
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            if len > 4096 && super::macho_is_executable(path) {
                w.helpers.push(path.to_path_buf());
            }
        }
        // Small text resources that may name the project's homepage / repository.
        if depth <= 3 && w.text_files.len() < 40 {
            let looks = name.ends_with(".json")
                || name.contains("licen")
                || name.contains("acknow")
                || name.contains("credits")
                || name.contains("readme")
                || name == "about.txt";
            let len = e.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
            if looks && len <= 2 << 20 && !name.ends_with(".runtimeconfig.json") {
                w.text_files.push(path.to_path_buf());
            }
        }
    }
}

fn is_py_minor(v: &str) -> bool {
    let mut it = v.split('.');
    matches!((it.next(), it.next(), it.next()), (Some("3"), Some(m), None) if !m.is_empty() && m.len() <= 2 && m.chars().all(|c| c.is_ascii_digit()))
}

/// `name.py`, or a legacy `name.pyc` next to where the source would be.
fn module_file(dir: &Path, name: &str) -> bool {
    dir.join(format!("{name}.py")).is_file() || dir.join(format!("{name}.pyc")).is_file()
}

/// A module named in the executable that really exists in a folder below Resources.
fn find_shell_module(resources: &Path, dotted: &BTreeSet<String>) -> Option<(PathBuf, String)> {
    let mut dirs = vec![resources.to_path_buf()];
    for _ in 0..2 {
        let sub: Vec<PathBuf> = dirs.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).take(400).collect();
        dirs.extend(sub);
    }
    dirs.sort();
    dirs.dedup();
    let mut hits: Vec<(PathBuf, String)> = Vec::new();
    for m in dotted {
        let Some((parent, leaf)) = m.rsplit_once('.') else { continue };
        let rel: PathBuf = parent.split('.').collect();
        for d in &dirs {
            let p = d.join(&rel);
            if p.is_dir() && (module_file(&p, leaf) || module_file(&p.join(leaf), "__main__")) {
                hits.push((d.clone(), m.clone()));
            }
        }
    }
    // Prefer names that look like a program over library modules.
    let rank = |m: &str| ["server", "serve", "main", "app", "cli", "daemon"].iter().position(|k| m.rsplit('.').next().unwrap_or(m).contains(k)).unwrap_or(99);
    hits.into_iter().min_by_key(|(d, m)| (rank(m), d.components().count()))
}

fn contains_python(dir: &Path) -> bool {
    WalkDir::new(dir).max_depth(3).into_iter().take(2000).flatten().any(|e| e.file_type().is_file() && has_ext(e.path(), "py"))
}

// ---------------------------------------------------------------------------
// Python
// ---------------------------------------------------------------------------

fn python_core(contents: &Path, resources: &Path, dict: &Dictionary, names: &[String], launcher: Option<&str>, w: &Walk) -> Option<PythonCore> {
    let brain_manifest = fs::read_to_string(resources.join("brain").join("manifest.json"))
        .ok()
        .and_then(|t| crate::pybrain::parse_manifest(&t).ok());
    let main_module = dict_str(dict, "MainModule");
    if w.site_dirs.is_empty() && w.py_versions.is_empty() && !w.pyinstaller && w.py2app_boot.is_none() && brain_manifest.is_none() {
        return None;
    }
    let norm = crate::pybrain::normalize_name;
    let mut core = PythonCore { site_dirs: w.site_dirs.clone(), ..Default::default() };

    core.packager = if brain_manifest.is_some() {
        "Manifest".into()
    } else if w.pyinstaller {
        "PyInstaller".into()
    } else if w.py2app_boot.is_some() {
        "py2app".into()
    } else if main_module.is_some() || w.site_dirs.iter().any(|d| file_name_lower(d) == "app_packages") {
        "Briefcase".into()
    } else {
        "Python-Laufzeit".into()
    };
    core.compiled_only = w.pyinstaller || w.py2app_boot.is_some();

    // Version: manifest > pyvenv.cfg > folder names (newest).
    core.version = brain_manifest
        .as_ref()
        .map(|m| m.python.clone())
        .or_else(|| w.pyvenv_cfg.as_deref().and_then(pyvenv_version))
        .or_else(|| w.py_versions.iter().max_by_key(|v| v.split('.').nth(1).and_then(|m| m.parse::<u32>().ok())).cloned());

    // Distributions.
    let mut owned: HashSet<String> = HashSet::new();
    for site in &core.site_dirs {
        let Ok(rd) = fs::read_dir(site) else { continue };
        for e in rd.flatten() {
            let lower = e.file_name().to_string_lossy().to_lowercase();
            if (lower.ends_with(".dist-info") || lower.ends_with(".egg-info")) && e.path().is_dir()
                && let Some(d) = read_dist(&e.path())
            {
                owned.extend(d.top_level.iter().map(|t| t.to_lowercase()));
                core.dists.push(d);
            }
        }
    }
    core.dists.sort_by_key(|d| norm(&d.name));
    core.dists.dedup_by(|a, b| norm(&a.name) == norm(&b.name));

    // The app's own code: top-level packages that no distribution owns.
    for site in &core.site_dirs {
        let Ok(rd) = fs::read_dir(site) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let lower = e.file_name().to_string_lossy().to_lowercase();
            if lower.starts_with('.') || lower == "__pycache__" || lower.ends_with(".dist-info") || lower.ends_with(".egg-info") {
                continue;
            }
            let import = lower.strip_suffix(".py").or_else(|| lower.strip_suffix(".pyc")).unwrap_or(&lower).to_string();
            if owned.contains(&import) || owned.contains(&lower) {
                continue;
            }
            let is_pkg = p.is_dir() && (module_file(&p, "__init__") || module_file(&p, "__main__"));
            let is_mod = p.is_file() && (lower.ends_with(".py") || lower.ends_with(".pyc"));
            if is_pkg || is_mod {
                core.orphans.push(p);
            }
        }
    }
    core.orphans.sort();

    // Pins from manifests / requirements files (used for names without a dist-info).
    if let Some(m) = &brain_manifest {
        core.pins.extend(m.dependencies.iter().map(|d| (d.name.clone(), d.version.clone())));
    }
    for r in &w.requirements {
        core.pins.extend(fs::read_to_string(r).map(|t| parse_requirements(&t)).unwrap_or_default());
    }
    let have: HashSet<String> = core.dists.iter().map(|d| norm(&d.name)).collect();
    core.pins.retain(|(n, _)| !have.contains(&norm(n)));
    let mut seen = HashSet::new();
    core.pins.retain(|(n, _)| seen.insert(norm(n)));

    // The app's own distribution.
    let manifest_pkg = brain_manifest.as_ref().map(|m| m.package.to_lowercase());
    core.app_dist = core
        .dists
        .iter()
        .find(|d| {
            let n = norm(&d.name);
            manifest_pkg.as_deref().is_some_and(|m| norm(m) == n)
                || names.iter().any(|a| *a == n || d.top_level.iter().any(|t| norm(t) == *a))
        })
        .map(|d| norm(&d.name));

    core.gui = python_gui(&core);
    core.entry = python_entry(contents, &core, main_module.as_deref(), manifest_pkg.as_deref(), names, launcher);
    if core.entry.is_none()
        && !core.compiled_only
        && let Some((_, m)) = &w.shell_module
    {
        core.entry = Some(Entry { args: vec!["-m".into(), m.clone()], script: None, source: "Startbefehl im Mac-Programm".into() });
    }
    Some(core)
}

fn pyvenv_version(p: &Path) -> Option<String> {
    let t = fs::read_to_string(p).ok()?;
    t.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        matches!(k.trim(), "version" | "version_info").then(|| v.trim().to_string())
    })
}

/// `name==version` lines of a requirements file.
pub fn parse_requirements(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let l = l.split('#').next()?.split(';').next()?.trim();
            let (n, v) = l.split_once("==")?;
            let n = n.split('[').next()?.trim();
            let v = v.trim();
            (!n.is_empty()
                && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                && !v.is_empty()
                && !v.contains(['*', ' ', ',']))
            .then(|| (n.to_string(), v.to_string()))
        })
        .collect()
}

/// Reads one *.dist-info / *.egg-info folder.
pub fn read_dist(meta_dir: &Path) -> Option<PyDist> {
    let egg = file_name_lower(meta_dir).ends_with(".egg-info");
    let meta = fs::read_to_string(meta_dir.join(if egg { "PKG-INFO" } else { "METADATA" })).ok()?;
    let mut d = PyDist { meta_dir: meta_dir.to_path_buf(), ..Default::default() };
    for line in meta.lines() {
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Name:") {
            d.name = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Version:") {
            d.version = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Requires-Dist:") {
            d.requires.push(v.trim().to_string());
        }
    }
    if d.name.is_empty() || d.version.is_empty() {
        return None;
    }
    let mut top = BTreeSet::new();
    let record = fs::read_to_string(meta_dir.join("RECORD")).unwrap_or_default();
    for line in record.lines() {
        let path = line.split(',').next().unwrap_or("").replace('\\', "/");
        if path.starts_with("..") || path.is_empty() {
            continue;
        }
        let lower = path.to_lowercase();
        if lower.ends_with(".so") || lower.ends_with(".dylib") || lower.contains(".so.") {
            d.native = true;
        }
        let first = path.split('/').next().unwrap_or("");
        if first.is_empty() || first.ends_with(".dist-info") || first.ends_with(".data") || first == "__pycache__" {
            continue;
        }
        top.insert(first.strip_suffix(".py").unwrap_or(first).to_string());
    }
    if let Ok(t) = fs::read_to_string(meta_dir.join("top_level.txt")) {
        top.extend(t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string));
    }
    d.top_level = top.into_iter().collect();
    let wheel = fs::read_to_string(meta_dir.join("WHEEL")).unwrap_or_default();
    let tags: Vec<&str> = wheel.lines().filter_map(|l| l.strip_prefix("Tag:")).map(str::trim).collect();
    if !tags.is_empty() && !tags.iter().all(|t| t.ends_with("-any")) {
        d.native = true;
    }
    d.pure = !d.native;
    if let Ok(t) = fs::read_to_string(meta_dir.join("entry_points.txt")) {
        let mut in_cs = false;
        for l in t.lines() {
            let l = l.trim();
            if l.starts_with('[') {
                in_cs = l == "[console_scripts]" || l == "[gui_scripts]";
            } else if in_cs && let Some((k, v)) = l.split_once('=') {
                d.console_scripts.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    Some(d)
}

/// GUI toolkits that exist for Windows too: (import name, label).
const PY_GUI: &[(&str, &str)] = &[
    ("tkinter", "Tk"),
    ("PyQt6", "Qt"),
    ("PyQt5", "Qt"),
    ("PySide6", "Qt"),
    ("PySide2", "Qt"),
    ("wx", "wxWidgets"),
    ("kivy", "Kivy"),
    ("pygame", "pygame"),
];

/// The GUI toolkit imported by the app's own code (not by some library it bundles).
fn python_gui(core: &PythonCore) -> Option<String> {
    let mut roots: Vec<PathBuf> = core.orphans.clone();
    if let Some(d) = core.dists.iter().find(|d| Some(crate::pybrain::normalize_name(&d.name)) == core.app_dist) {
        for t in &d.top_level {
            for s in &core.site_dirs {
                roots.extend([s.join(t), s.join(format!("{t}.py"))]);
            }
        }
    }
    let files = roots
        .iter()
        .filter(|r| r.exists())
        .flat_map(|r| walkdir::WalkDir::new(r).into_iter().flatten())
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "py"))
        .take(3000);
    let mut hits = vec![0usize; PY_GUI.len()];
    for f in files {
        if f.metadata().map_or(true, |m| m.len() > 2 << 20) {
            continue;
        }
        let Ok(bytes) = fs::read(f.path()) else { continue };
        for l in String::from_utf8_lossy(&bytes).lines() {
            if let Some(i) = gui_import(l) {
                hits[i] += 1;
            }
        }
    }
    let (i, n) = hits.iter().enumerate().max_by_key(|(i, n)| (**n, usize::MAX - i))?;
    (*n > 0).then(|| PY_GUI[i].1.to_string())
}

/// Index into `PY_GUI` if this source line imports one of the toolkits.
fn gui_import(line: &str) -> Option<usize> {
    let l = line.trim_start();
    let rest = l.strip_prefix("import ").or_else(|| l.strip_prefix("from "))?;
    let top = rest.trim_start().split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next()?;
    PY_GUI.iter().position(|(m, _)| *m == top)
}

fn python_entry(contents: &Path, core: &PythonCore, main_module: Option<&str>, manifest_pkg: Option<&str>, names: &[String], launcher: Option<&str>) -> Option<Entry> {
    if core.compiled_only {
        return None;
    }
    let norm = crate::pybrain::normalize_name;
    let find_pkg = |module: &str| -> Option<PathBuf> {
        let top = module.split('.').next()?;
        core.site_dirs.iter().map(|s| s.join(top)).find(|p| p.is_dir())
    };
    let module_entry = |module: &str, source: &str| -> Entry {
        let mut args = vec!["-m".to_string(), module.to_string()];
        // GUI apps open their window without a subcommand.
        if core.gui.is_none() && let Some(cmd) = find_pkg(module).and_then(|p| serve_subcommand(&p)) {
            args.push(cmd);
        }
        Entry { args, script: None, source: source.to_string() }
    };
    // 1. Launcher script of the Mac app (`python3 -m pkg …` / `python3 app.py`).
    let scripts: Vec<String> = launcher.into_iter().map(str::to_string).chain(launcher_scripts(contents)).collect();
    for text in &scripts {
        if let Some(e) = parse_python_launcher(text, core) {
            return Some(e);
        }
    }
    // 2. Briefcase: Info.plist MainModule.
    if let Some(m) = main_module.filter(|m| is_module_path(m)) {
        return Some(module_entry(m, "Info.plist (MainModule)"));
    }
    // 3. Freefall-style brain manifest: the package's own CLI.
    if let Some(p) = manifest_pkg.filter(|p| find_pkg(p).is_some_and(|d| d.join("__main__.py").is_file())) {
        return Some(module_entry(p, "brain/manifest.json"));
    }
    // 4. console_scripts of the app's own distribution.
    if let Some(d) = core.dists.iter().find(|d| Some(norm(&d.name)) == core.app_dist) {
        let cs = d.console_scripts.iter().find(|(k, _)| names.contains(&norm(k))).or_else(|| d.console_scripts.first());
        if let Some((cmd, target)) = cs {
            let (module, func) = target.split_once(':').map(|(m, f)| (m.trim(), f.trim())).unwrap_or((target.as_str(), ""));
            let top = module.split('.').next().unwrap_or(module);
            if find_pkg(top).is_some_and(|p| p.join("__main__.py").is_file()) {
                return Some(module_entry(top, &format!("entry_points.txt ({cmd})")));
            }
            let func = func.split_whitespace().next().unwrap_or("");
            if is_module_path(module) && is_module_path(func) {
                let mut args = vec!["-c".to_string(), format!("import sys, {module} as m; sys.argv[0] = {cmd:?}; sys.exit(m.{func}())")];
                if let Some(c) = find_pkg(top).and_then(|p| serve_subcommand(&p)) {
                    args.push(c);
                }
                return Some(Entry { args, script: None, source: format!("entry_points.txt ({cmd})") });
            }
        }
        // App distribution without scripts: its package, if runnable.
        for t in &d.top_level {
            if find_pkg(t).is_some_and(|p| p.join("__main__.py").is_file()) {
                return Some(module_entry(t, "Paket mit __main__.py"));
            }
        }
    }
    // 5. The app's own (orphan) package or script named like the app.
    for o in &core.orphans {
        let n = file_name_lower(o);
        let stem = n.strip_suffix(".py").unwrap_or(&n).to_string();
        let matches = names.contains(&norm(&stem)) || matches!(stem.as_str(), "main" | "app" | "__main__");
        if !matches {
            continue;
        }
        if o.is_dir() && o.join("__main__.py").is_file() {
            return Some(module_entry(&stem, "Paket mit __main__.py"));
        }
        if o.is_file() {
            return Some(Entry { args: vec![], script: Some(o.clone()), source: "Python-Skript im Bundle".into() });
        }
    }
    None
}

fn is_module_path(s: &str) -> bool {
    !s.is_empty()
        && s.split('.').all(|p| !p.is_empty() && !p.starts_with(|c: char| c.is_ascii_digit()) && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// Text launcher scripts in Contents/MacOS and Contents/Resources (shell, .command).
fn launcher_scripts(contents: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["MacOS", "Resources"] {
        let Some(d) = child_ci(contents, dir) else { continue };
        let Ok(rd) = fs::read_dir(d) else { continue };
        for e in rd.flatten().take(500) {
            let p = e.path();
            let n = file_name_lower(&p);
            if p.is_file() && (p.extension().is_none() || n.ends_with(".sh") || n.ends_with(".command"))
                && let Some(t) = read_script(&p)
            {
                out.push(t);
            }
        }
    }
    out
}

/// The text of a small script file (shebang), or None.
fn read_script(p: &Path) -> Option<String> {
    let len = fs::metadata(p).ok()?.len();
    if len > 256 * 1024 {
        return None;
    }
    let bytes = fs::read(p).ok()?;
    bytes.starts_with(b"#!").then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// Finds `python… -m pkg [args]` or `python… script.py` in a launcher script.
fn parse_python_launcher(text: &str, core: &PythonCore) -> Option<Entry> {
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let toks = shell_words(line);
        let Some(pi) = toks.iter().position(|t| {
            let f = t.rsplit('/').next().unwrap_or(t).to_lowercase();
            f.starts_with("python") && !f.ends_with(".py")
        }) else {
            continue;
        };
        let rest = &toks[pi + 1..];
        let mut i = 0;
        while i < rest.len() && rest[i].starts_with('-') && rest[i] != "-m" {
            i += 1; // interpreter flags like -u, -B, -E
        }
        let args: Vec<String> = rest[i..].iter().filter(|a| !a.starts_with('$')).cloned().collect();
        if args.first().map(String::as_str) == Some("-m") && args.get(1).is_some_and(|m| is_module_path(m)) {
            return Some(Entry { args, script: None, source: "Startskript der Mac-App".into() });
        }
        if let Some(script) = args.first().filter(|a| a.to_lowercase().ends_with(".py")) {
            let file = script.rsplit('/').next().unwrap_or(script);
            let found = core
                .site_dirs
                .iter()
                .filter_map(|s| s.parent().map(Path::to_path_buf))
                .chain(core.site_dirs.iter().cloned())
                .map(|d| d.join(file))
                .find(|p| p.is_file());
            if let Some(p) = found {
                return Some(Entry { args: args[1..].to_vec(), script: Some(p), source: "Startskript der Mac-App".into() });
            }
        }
    }
    None
}

/// Minimal shell word splitting (quotes, no expansion).
fn shell_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, ' ' | '\t') => {
                if !cur.is_empty() || any {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, ';' | '&' | '|') => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                break;
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() || any {
        out.push(cur);
    }
    out
}

/// A long-running subcommand of the package's CLI (argparse / click / typer), e.g. "serve".
fn serve_subcommand(pkg_dir: &Path) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for f in ["__main__.py", "cli.py", "main.py", "app.py", "__init__.py"] {
        let Ok(t) = fs::read_to_string(pkg_dir.join(f)) else { continue };
        if t.len() > 2 << 20 {
            continue;
        }
        found.extend(subcommands(&t));
    }
    SERVE_COMMANDS.iter().find(|c| found.iter().any(|f| f == *c)).map(|c| c.to_string())
}

/// Subcommand names declared in Python CLI source.
pub fn subcommands(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    // argparse: every `add_parser("name"`, also several per line or wrapped ones.
    out.extend(src.split("add_parser(").skip(1).filter_map(first_string));
    let lines: Vec<&str> = src.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with('@') && let Some(pos) = t.find(".command(") {
            if let Some(name) = first_string(&t[pos + 9..]) {
                out.push(name);
            } else if let Some(def) = lines.iter().skip(i + 1).take(6).find_map(|l| l.trim().strip_prefix("def ").or_else(|| l.trim().strip_prefix("async def "))) {
                let name: String = def.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                out.push(name.replace('_', "-"));
            }
        }
    }
    out
}

fn first_string(s: &str) -> Option<String> {
    let s = s.trim_start();
    let s = s.strip_prefix("name=").unwrap_or(s).trim_start();
    let q = s.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let rest = &s[1..];
    let end = rest.find(q)?;
    let v = &rest[..end];
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))).then(|| v.to_string())
}

// ---------------------------------------------------------------------------
// Node.js
// ---------------------------------------------------------------------------

fn node_core(resources: &Path, launcher: Option<&str>, w: &Walk) -> Option<NodeCore> {
    let launcher_node = launcher.is_some_and(|t| t.lines().any(|l| shell_words(l).iter().any(|w| w.rsplit('/').next() == Some("node"))));
    if w.node_binaries.is_empty() && !launcher_node {
        return None;
    }
    let mut core = NodeCore { node_binary: w.node_binaries.first().cloned(), ..Default::default() };
    core.node_version = core.node_binary.as_deref().and_then(node_binary_version);

    // App root: package.json closest to Resources with a usable entry.
    let mut pkgs = w.package_jsons.clone();
    pkgs.sort_by_key(|p| p.components().count());
    for pj in pkgs {
        let Ok(text) = fs::read_to_string(&pj) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let dir = pj.parent().unwrap_or(resources).to_path_buf();
        let entry = node_entry(&dir, &v, launcher);
        if entry.is_none() && core.app_dir.is_some() {
            continue;
        }
        core.name = v["name"].as_str().map(str::to_string);
        core.version = v["version"].as_str().map(str::to_string);
        core.has_node_modules = dir.join("node_modules").is_dir();
        core.app_dir = Some(dir);
        core.entry = entry;
        if core.entry.is_some() {
            break;
        }
    }
    if let Some(dir) = &core.app_dir {
        core.native_addons = WalkDir::new(dir)
            .follow_links(false)
            .into_iter()
            .take(200_000)
            .flatten()
            .filter(|e| e.file_type().is_file() && has_ext(e.path(), "node"))
            .map(|e| e.into_path())
            .take(50)
            .collect();
    }
    Some(core)
}

fn node_entry(dir: &Path, pkg: &serde_json::Value, launcher: Option<&str>) -> Option<Entry> {
    let file = |rel: &str| -> Option<PathBuf> {
        let rel = rel.trim_start_matches("./");
        if rel.contains("..") {
            return None;
        }
        let p = dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
        ["js", "mjs", "cjs"]
            .iter()
            .map(|e| dir.join(format!("{rel}.{e}")))
            .find(|p| p.is_file())
            .or_else(|| Some(dir.join(rel).join("index.js")).filter(|p| p.is_file()))
    };
    // Launcher script: `node path/app.js args`.
    if let Some(t) = launcher {
        for l in t.lines() {
            let toks = shell_words(l.trim());
            if let Some(i) = toks.iter().position(|w| w.rsplit('/').next() == Some("node"))
                && let Some(js) = toks.get(i + 1)
                && let Some(p) = file(js.rsplit('/').next().unwrap_or(js))
            {
                return Some(Entry { args: toks[i + 2..].iter().filter(|a| !a.starts_with('$')).cloned().collect(), script: Some(p), source: "Startskript der Mac-App".into() });
            }
        }
    }
    if let Some(p) = pkg["main"].as_str().and_then(file) {
        return Some(Entry { args: vec![], script: Some(p), source: "package.json (main)".into() });
    }
    let bin = pkg["bin"]
        .as_str()
        .map(str::to_string)
        .or_else(|| pkg["bin"].as_object().and_then(|o| o.values().next()).and_then(|v| v.as_str()).map(str::to_string));
    if let Some(p) = bin.as_deref().and_then(file) {
        return Some(Entry { args: vec![], script: Some(p), source: "package.json (bin)".into() });
    }
    if let Some(start) = pkg["scripts"]["start"].as_str() {
        let toks = shell_words(start);
        if toks.first().map(String::as_str) == Some("node")
            && let Some(p) = toks.get(1).and_then(|s| file(s))
        {
            return Some(Entry { args: toks[2..].to_vec(), script: Some(p), source: "package.json (scripts.start)".into() });
        }
    }
    file("index.js").map(|p| Entry { args: vec![], script: Some(p), source: "index.js".into() })
}

/// Node version of a bundled binary, from its `process.release` headers URL.
fn node_binary_version(p: &Path) -> Option<String> {
    let mut found = None;
    scan_strings(p, 160 << 20, 20, |s| {
        if found.is_none()
            && let Some(i) = s.find("nodejs.org/download/release/v")
        {
            let v: String = s[i + 29..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if v.split('.').count() == 3 {
                found = Some(v);
            }
        }
    });
    found
}

// ---------------------------------------------------------------------------
// .NET
// ---------------------------------------------------------------------------

fn dotnet_core(w: &Walk) -> Option<DotnetCore> {
    let rc = w.runtimeconfigs.first()?;
    let mut core = DotnetCore { self_contained: w.coreclr, ..Default::default() };
    let name = rc.file_name()?.to_string_lossy().to_string();
    let stem = &name[..name.len() - ".runtimeconfig.json".len()];
    core.main_dll = Some(rc.with_file_name(format!("{stem}.dll"))).filter(|p| p.is_file());
    if let Ok(t) = fs::read_to_string(rc)
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&t)
    {
        let opts = &v["runtimeOptions"];
        let fw = opts.get("framework").cloned().or_else(|| opts["frameworks"].get(0).cloned()).or_else(|| opts["includedFrameworks"].get(0).cloned());
        if let Some(f) = fw {
            core.framework = Some(format!("{} {}", f["name"].as_str().unwrap_or("?"), f["version"].as_str().unwrap_or("")).trim().to_string());
        }
        if opts.get("includedFrameworks").is_some() {
            core.self_contained = true;
        }
    }
    for (dll, ui) in [
        ("avalonia.dll", "Avalonia"),
        ("microsoft.maui.dll", "MAUI"),
        ("uno.ui.dll", "Uno"),
        ("eto.dll", "Eto.Forms"),
        ("xamarin.mac.dll", "Xamarin.Mac"),
        ("microsoft.macos.dll", ".NET for macOS"),
    ] {
        if w.dll_names.iter().any(|n| n == dll) {
            core.ui = Some(ui.into());
            break;
        }
    }
    Some(core)
}

// ---------------------------------------------------------------------------
// Helpers, strings, links
// ---------------------------------------------------------------------------

/// Guesses the language of a Mach-O helper program.
fn helper_lang(p: &Path) -> String {
    // Go and Rust markers win over Swift ones (they may link Swift libraries too).
    let mut lang = None;
    scan_strings(p, HELPER_READ_LIMIT, 6, |s| {
        if s.contains("Go build ID") || s.contains("runtime.gopanic") {
            lang = Some("Go");
        } else if lang != Some("Go") && (s.contains("/rustc/") || s.contains("rust_panic")) {
            lang = Some("Rust");
        } else if lang.is_none() && s.contains("libswiftCore") {
            lang = Some("Swift");
        }
    });
    lang.unwrap_or("C/C++/Objective-C").to_string()
}

/// Calls `f` for every printable ASCII run of at least `min` bytes in the first `limit` bytes.
pub fn scan_strings(p: &Path, limit: u64, min: usize, mut f: impl FnMut(&str)) {
    let Ok(file) = File::open(p) else { return };
    let mut r = file.take(limit);
    let mut buf = vec![0u8; 1 << 20];
    let mut cur: Vec<u8> = Vec::with_capacity(256);
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            if (0x20..0x7f).contains(&b) || b == b'\t' {
                if cur.len() < 4096 {
                    cur.push(b);
                }
            } else {
                if cur.len() >= min {
                    f(std::str::from_utf8(&cur).unwrap_or(""));
                }
                cur.clear();
            }
        }
    }
    if cur.len() >= min {
        f(std::str::from_utf8(&cur).unwrap_or(""));
    }
}

/// http(s) URLs in free text.
pub fn extract_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let s = &rest[i..];
        if s.starts_with("https://") || s.starts_with("http://") {
            let end = s
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '(' | ']' | '[' | '`' | '\\' | ',' | '{' | '}'))
                .unwrap_or(s.len());
            let url = s[..end].trim_end_matches(['.', ';', ':']);
            if url.len() > 12 && url.len() < 300 {
                out.push(url.to_string());
            }
            rest = &s[end.max(4)..];
        } else {
            rest = &s[4..];
        }
        if out.len() > 100 {
            break;
        }
    }
    out
}

fn collect_plist_urls(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.extend(extract_urls(s)),
        Value::Array(a) => a.iter().for_each(|x| collect_plist_urls(x, out)),
        Value::Dictionary(d) => d.values().for_each(|x| collect_plist_urls(x, out)),
        _ => {}
    }
}

/// Normalised names the app may be known by (bundle name, executable, bundle id parts).
fn app_names(dict: &Dictionary, app_name: &str, exe: Option<&Path>) -> Vec<String> {
    let mut names = BTreeSet::new();
    let norm = crate::pybrain::normalize_name;
    names.insert(norm(app_name));
    for k in ["CFBundleName", "CFBundleExecutable", "CFBundleDisplayName"] {
        if let Some(v) = dict_str(dict, k) {
            names.insert(norm(&v));
        }
    }
    if let Some(e) = exe.and_then(|e| e.file_name()) {
        names.insert(norm(&e.to_string_lossy()));
    }
    if let Some(id) = dict_str(dict, "CFBundleIdentifier") {
        for part in id.split('.').skip(1) {
            let p = part.to_lowercase();
            if p.len() > 2 && !matches!(p.as_str(), "app" | "mac" | "macos" | "osx" | "github" | "desktop" | "com" | "org" | "net") {
                names.insert(norm(&p));
            }
        }
    }
    names.retain(|n| !n.is_empty());
    names.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Tree(PathBuf);
    impl Tree {
        fn new(tag: &str) -> Tree {
            let d = std::env::temp_dir().join(format!("machdock-rt-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Tree(d)
        }
        fn file(&self, rel: &str, body: &[u8]) -> &Self {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::File::create(p).unwrap().write_all(body).unwrap();
            self
        }
        fn contents(&self) -> PathBuf {
            self.0.join("Demo.app").join("Contents")
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn macho_exe() -> Vec<u8> {
        // thin arm64 MH_EXECUTE header + padding + strings
        let mut b = vec![0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 0x01, 0, 0, 0, 0, 2, 0, 0, 0];
        b.extend(vec![0u8; 5000]);
        b.extend(b"/System/Library/Frameworks/SwiftUI.framework/Versions/A/SwiftUI\0/usr/lib/swift/libswiftCore.dylib\0");
        b.extend(b"https://github.com/acme/demo/releases\0");
        b
    }

    fn dict(name: &str, extra: &[(&str, &str)]) -> Dictionary {
        let mut d = Dictionary::new();
        d.insert("CFBundleName".into(), Value::String(name.into()));
        d.insert("CFBundleExecutable".into(), Value::String(name.into()));
        d.insert("CFBundleIdentifier".into(), Value::String(format!("com.acme.{}", name.to_lowercase())));
        for (k, v) in extra {
            d.insert((*k).into(), Value::String((*v).into()));
        }
        d
    }

    const SITE: &str = "Demo.app/Contents/Resources/core/python/lib/python3.12/site-packages";

    #[test]
    fn python_core_with_console_script_and_serve() {
        let t = Tree::new("py");
        t.file("Demo.app/Contents/MacOS/Demo", &macho_exe())
            .file(&format!("{SITE}/demo/__init__.py"), b"")
            .file(&format!("{SITE}/demo/__main__.py"), b"from demo.cli import main\nmain()\n")
            .file(&format!("{SITE}/demo/cli.py"), b"p = sub.add_parser(\"doctor\")\ns = sub.add_parser('serve', help='x')\n")
            .file(&format!("{SITE}/demo-1.2.0.dist-info/METADATA"), b"Name: demo\nVersion: 1.2.0\nRequires-Dist: anyio>=4\nRequires-Dist: pyobjc-core; sys_platform == \"darwin\"\n\nlong text")
            .file(&format!("{SITE}/demo-1.2.0.dist-info/WHEEL"), b"Wheel-Version: 1.0\nTag: py3-none-any\n")
            .file(&format!("{SITE}/demo-1.2.0.dist-info/RECORD"), b"demo/__init__.py,,\ndemo/cli.py,,\n../../../bin/demo,,\n")
            .file(&format!("{SITE}/demo-1.2.0.dist-info/entry_points.txt"), b"[console_scripts]\ndemo = demo.cli:main\n")
            .file(&format!("{SITE}/anyio/__init__.py"), b"")
            .file(&format!("{SITE}/anyio-4.0.0.dist-info/METADATA"), b"Name: anyio\nVersion: 4.0.0\n")
            .file(&format!("{SITE}/anyio-4.0.0.dist-info/WHEEL"), b"Tag: py3-none-any\n")
            .file(&format!("{SITE}/anyio-4.0.0.dist-info/RECORD"), b"anyio/__init__.py,,\n")
            .file(&format!("{SITE}/numpy/core/_x.cpython-312-darwin.so"), b"x")
            .file(&format!("{SITE}/numpy-2.0.0.dist-info/METADATA"), b"Name: numpy\nVersion: 2.0.0\n")
            .file(&format!("{SITE}/numpy-2.0.0.dist-info/WHEEL"), b"Tag: cp312-cp312-macosx_14_0_arm64\n")
            .file(&format!("{SITE}/numpy-2.0.0.dist-info/RECORD"), b"numpy/core/_x.cpython-312-darwin.so,,\n")
            .file(&format!("{SITE}/helperlib.py"), b"x=1\n");
        let c = t.contents();
        let exe = c.join("MacOS").join("Demo");
        let s = scan_runtimes(&c, &dict("Demo", &[]), "Demo", Some(&exe));
        assert_eq!(s.shell, vec!["SwiftUI".to_string(), "Swift".to_string()]);
        let py = s.python.expect("python core");
        assert_eq!(py.version.as_deref(), Some("3.12"));
        assert_eq!(py.packager, "Python-Laufzeit");
        assert_eq!(py.dists.len(), 3);
        let numpy = py.dists.iter().find(|d| d.name == "numpy").unwrap();
        assert!(numpy.native && !numpy.pure);
        assert!(py.dists.iter().find(|d| d.name == "anyio").unwrap().pure);
        assert_eq!(py.app_dist.as_deref(), Some("demo"));
        assert_eq!(py.orphans.len(), 1, "{:?}", py.orphans);
        let e = py.entry.expect("entry");
        assert_eq!(e.args, vec!["-m", "demo", "serve"]);
        assert!(e.source.contains("entry_points"));
        assert!(s.urls.iter().any(|u| u.contains("github.com/acme/demo")));
    }

    #[test]
    fn tk_app_keeps_its_own_window() {
        let t = Tree::new("tk");
        t.file("Demo.app/Contents/MacOS/Demo", b"\xcf\xfa\xed\xfe")
            .file(&format!("{SITE}/demo/__init__.py"), b"import sys\nfrom tkinter import ttk\n")
            .file(&format!("{SITE}/demo/__main__.py"), b"s = sub.add_parser('serve')\n")
            .file(&format!("{SITE}/demo-1.0.dist-info/METADATA"), b"Name: demo\nVersion: 1.0\n")
            .file(&format!("{SITE}/demo-1.0.dist-info/RECORD"), b"demo/__init__.py,,\ndemo/__main__.py,,\n")
            .file(&format!("{SITE}/lib/__init__.py"), b"import PyQt5\n")
            .file(&format!("{SITE}/lib-1.0.dist-info/METADATA"), b"Name: lib\nVersion: 1.0\n")
            .file(&format!("{SITE}/lib-1.0.dist-info/RECORD"), b"lib/__init__.py,,\n");
        let c = t.contents();
        let exe = c.join("MacOS").join("Demo");
        let py = scan_runtimes(&c, &dict("Demo", &[]), "Demo", Some(&exe)).python.expect("python core");
        assert_eq!(py.gui.as_deref(), Some("Tk"));
        assert_eq!(py.entry.unwrap().args, vec!["-m", "demo"]);
        assert_eq!(gui_import("import wxpusher"), None);
        assert_eq!(gui_import("    from PyQt5.QtWidgets import QApplication"), Some(2));
    }

    #[test]
    fn module_named_in_swift_shell() {
        let t = Tree::new("sm");
        let mut exe = macho_exe();
        exe.extend(b"com.apple.security\0app.standalone_server\0");
        t.file("Demo.app/Contents/MacOS/Demo", &exe)
            .file("Demo.app/Contents/Resources/backend/app/__init__.pyc", b"x")
            .file("Demo.app/Contents/Resources/backend/app/standalone_server.pyc", b"x")
            .file("Demo.app/Contents/Resources/python/six.py", b"")
            .file("Demo.app/Contents/Resources/python/six-1.17.0.dist-info/METADATA", b"Name: six\nVersion: 1.17.0\n")
            .file("Demo.app/Contents/Resources/python/six-1.17.0.dist-info/RECORD", b"six.py,,\n")
            .file("Demo.app/Contents/Frameworks/Python.framework/Versions/3.12/lib/python3.12/os.pyc", b"x");
        let c = t.contents();
        let s = scan_runtimes(&c, &dict("Demo", &[]), "Demo", Some(&c.join("MacOS").join("Demo")));
        let py = s.python.unwrap();
        assert_eq!(py.version.as_deref(), Some("3.12"));
        assert_eq!(py.entry.unwrap().args, vec!["-m", "app.standalone_server"]);
        assert_eq!(py.dists.len(), 1);
        assert!(py.orphans.iter().any(|o| o.ends_with("app")) && py.orphans.len() == 1, "{:?}", py.orphans);
    }

    #[test]
    fn briefcase_main_module() {
        let t = Tree::new("bc");
        t.file("Demo.app/Contents/MacOS/Demo", &macho_exe())
            .file("Demo.app/Contents/Resources/app/demoapp/__init__.py", b"")
            .file("Demo.app/Contents/Resources/app/demoapp/__main__.py", b"")
            .file("Demo.app/Contents/Resources/app_packages/toga-0.4.dist-info/METADATA", b"Name: toga\nVersion: 0.4\n")
            .file("Demo.app/Contents/Frameworks/Python.framework/Versions/3.11/lib/libpython3.11.dylib", b"x");
        let s = scan_runtimes(&t.contents(), &dict("Demo", &[("MainModule", "demoapp")]), "Demo", None);
        let py = s.python.unwrap();
        assert_eq!(py.packager, "Briefcase");
        assert_eq!(py.version.as_deref(), Some("3.11"));
        assert_eq!(py.entry.unwrap().args, vec!["-m", "demoapp"]);
    }

    #[test]
    fn launcher_script_and_pyinstaller() {
        let t = Tree::new("ls");
        t.file("Demo.app/Contents/MacOS/Demo", b"#!/bin/sh\nDIR=$(dirname \"$0\")\nexec \"$DIR/../Resources/py/bin/python3\" -u -m demo.web --port 8080 \"$@\"\n")
            .file(&format!("{SITE}/demo/__init__.py"), b"");
        let c = t.contents();
        let exe = c.join("MacOS").join("Demo");
        let s = scan_runtimes(&c, &dict("Other", &[]), "Other", Some(&exe));
        assert_eq!(s.python.unwrap().entry.unwrap().args, vec!["-m", "demo.web", "--port", "8080"]);

        let t2 = Tree::new("pi");
        t2.file("Demo.app/Contents/MacOS/Demo", &macho_exe()).file("Demo.app/Contents/Frameworks/base_library.zip", b"PK");
        let s2 = scan_runtimes(&t2.contents(), &dict("Demo", &[]), "Demo", None);
        let py = s2.python.unwrap();
        assert_eq!(py.packager, "PyInstaller");
        assert!(py.compiled_only && py.entry.is_none());
    }

    #[test]
    fn node_dotnet_frameworks_helpers() {
        let t = Tree::new("nd");
        let mut node = macho_exe();
        node.extend(b"https://nodejs.org/download/release/v22.11.0/node-v22.11.0-headers.tar.gz\0");
        let mut gohelper = macho_exe();
        gohelper.extend(b"\0Go build ID: \"abc\"\0");
        t.file("Demo.app/Contents/MacOS/Demo", &macho_exe())
            .file("Demo.app/Contents/Resources/bin/node", &node)
            .file("Demo.app/Contents/Resources/server/package.json", br#"{"name":"demo-server","version":"3.1.0","main":"dist/index"}"#)
            .file("Demo.app/Contents/Resources/server/dist/index.js", b"console.log(1)")
            .file("Demo.app/Contents/Resources/server/node_modules/fsevents/fsevents.node", b"x")
            .file("Demo.app/Contents/Resources/bin/sync-helper", &gohelper)
            .file("Demo.app/Contents/Frameworks/QtCore.framework/QtCore", b"x")
            .file("Demo.app/Contents/MacOS/Demo.runtimeconfig.json", br#"{"runtimeOptions":{"framework":{"name":"Microsoft.NETCore.App","version":"8.0.0"}}}"#)
            .file("Demo.app/Contents/MacOS/Demo.dll", b"MZ")
            .file("Demo.app/Contents/MacOS/Avalonia.dll", b"MZ");
        let c = t.contents();
        let exe = c.join("MacOS").join("Demo");
        let s = scan_runtimes(&c, &dict("Demo", &[]), "Demo", Some(&exe));
        let n = s.node.expect("node");
        assert_eq!(n.node_version.as_deref(), Some("22.11.0"));
        assert_eq!(n.name.as_deref(), Some("demo-server"));
        assert!(n.entry.unwrap().script.unwrap().ends_with("index.js"));
        assert_eq!(n.native_addons.len(), 1);
        let d = s.dotnet.expect("dotnet");
        assert_eq!(d.ui.as_deref(), Some("Avalonia"));
        assert_eq!(d.framework.as_deref(), Some("Microsoft.NETCore.App 8.0.0"));
        assert!(s.frameworks.contains(&"Qt".to_string()));
        assert_eq!(s.helpers.len(), 1, "{:?}", s.helpers);
        assert_eq!(s.helpers[0].lang, "Go");
        assert!(s.helpers[0].rel_path.ends_with("Resources/bin/sync-helper"));
    }

    #[test]
    fn small_parsers() {
        assert_eq!(parse_requirements("a==1.0\n# c\nb>=2\nc[x]==3 ; python_version>'3'\n"), vec![("a".into(), "1.0".into()), ("c".into(), "3".into())]);
        assert_eq!(subcommands("@cli.command()\ndef run_server():\n  pass\n@app.command(\"gui\")\n"), vec!["run-server", "gui"]);
        assert_eq!(subcommands("s.add_parser('a'); s.add_parser(\n    \"serve\", help='x')\n"), vec!["a", "serve"]);
        assert_eq!(shell_words("exec \"a b\" -m x \"$@\""), vec!["exec", "a b", "-m", "x", "$@"]);
        assert_eq!(extract_urls("see https://github.com/a/b. and (http://x.io/y)"), vec!["https://github.com/a/b", "http://x.io/y"]);
        assert!(is_py_minor("3.13") && !is_py_minor("3") && !is_py_minor("2.7"));
    }
}
