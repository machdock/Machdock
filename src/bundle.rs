//! Analysis of macOS `.app` bundles: Info.plist, icon, Mach-O architectures
//! and the kind of app (Electron, Java, Wine wrapper, ...).

use crate::model::{AppInfo, AppKind, Arch};
use anyhow::{Result, bail};
use plist::{Dictionary, Value};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

mod runtimes;
#[allow(unused_imports)]
pub use runtimes::{extract_urls, read_dist, scan_runtimes, scan_strings};

const PLIST_TEXT_LIMIT: usize = 200 * 1024;
/// Safety limit for full bundle walks (number of entries).
const WALK_LIMIT: usize = 500_000;

/// Analyse an extracted `Foo.app` directory.
pub fn analyze(app_dir: &Path) -> Result<AppInfo> {
    if !app_dir.is_dir() {
        bail!("{}", crate::tf!("Kein gültiges App-Bundle (kein Ordner): {}", app_dir.display()));
    }
    let contents = child_ci(app_dir, "Contents").unwrap_or_else(|| app_dir.join("Contents"));
    let resources = child_ci(&contents, "Resources").unwrap_or_else(|| contents.join("Resources"));

    let plist_path = child_ci(&contents, "Info.plist")
        // iOS-style / flat bundles
        .or_else(|| child_ci(app_dir, "Info.plist"));
    let dict = plist_path.as_deref().and_then(read_plist).unwrap_or_default();

    let info_plist_text = if plist_path.is_none() {
        crate::i18n::tr("(Keine Info.plist gefunden)").to_string()
    } else if dict.is_empty() {
        crate::i18n::tr("(Info.plist konnte nicht gelesen werden)").to_string()
    } else {
        render_plist(&dict)
    };

    let stem = app_dir
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| crate::i18n::tr("Unbenannte App").into());
    let name = dict_str(&dict, "CFBundleDisplayName")
        .or_else(|| dict_str(&dict, "CFBundleName"))
        .unwrap_or(stem);

    let bundle_id = dict_str(&dict, "CFBundleIdentifier");
    let version = dict_str(&dict, "CFBundleShortVersionString")
        .or_else(|| dict_str(&dict, "CFBundleVersion"));
    let min_macos = dict_str(&dict, "LSMinimumSystemVersion");
    let copyright = dict_str(&dict, "NSHumanReadableCopyright");

    let executable = find_executable(&contents, &dict, &name);
    let archs = executable.as_deref().map(parse_macho).unwrap_or_default();

    let icon_path = find_icon(&resources, &dict);
    let icon = icon_path.as_deref().and_then(crate::icon::load_icns);

    // One walk over the whole bundle: size + Windows .exe candidates.
    let mut size_bytes: u64 = 0;
    let mut exe_candidates: Vec<(PathBuf, u64)> = Vec::new();
    for entry in WalkDir::new(app_dir)
        .follow_links(false)
        .into_iter()
        .take(WALK_LIMIT)
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        size_bytes = size_bytes.saturating_add(len);
        if has_ext(entry.path(), "exe") && is_relevant_exe(entry.path()) {
            exe_candidates.push((entry.into_path(), len));
        }
    }

    let runtimes = scan_runtimes(&contents, &dict, &name, executable.as_deref());
    let kind = detect_kind(app_dir, &contents, &resources, &dict, &name, exe_candidates, &runtimes);

    Ok(AppInfo {
        bundle_path: app_dir.to_path_buf(),
        name,
        bundle_id,
        version,
        min_macos,
        copyright,
        executable,
        archs,
        kind,
        icon_path,
        icon,
        info_plist_text,
        size_bytes,
        runtimes,
    })
}

// ---------------------------------------------------------------------------
// Helpers: files & plists
// ---------------------------------------------------------------------------

/// Find a child entry by name, case-insensitively.
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        e.file_name()
            .to_str()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
            .then(|| e.path())
    })
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn file_name_lower(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn norm_lower(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn read_plist(path: &Path) -> Option<Dictionary> {
    // Guard against huge / bogus files (e.g. symlink stubs are tiny and fail anyway).
    let len = std::fs::metadata(path).ok()?.len();
    if len == 0 || len > 32 * 1024 * 1024 {
        return None;
    }
    Value::from_file(path).ok()?.into_dictionary()
}

fn dict_str(dict: &Dictionary, key: &str) -> Option<String> {
    let s = dict.get(key)?.as_string()?.trim();
    (!s.is_empty()).then(|| s.to_string())
}

fn render_plist(dict: &Dictionary) -> String {
    let mut buf = Vec::new();
    if Value::Dictionary(dict.clone()).to_writer_xml(&mut buf).is_err() {
        return crate::i18n::tr("(Info.plist konnte nicht dargestellt werden)").into();
    }
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if text.len() > PLIST_TEXT_LIMIT {
        let mut end = PLIST_TEXT_LIMIT;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(crate::i18n::tr("\n… (gekürzt)"));
    }
    text
}

fn find_executable(contents: &Path, dict: &Dictionary, name: &str) -> Option<PathBuf> {
    let macos = child_ci(contents, "MacOS")?;
    if let Some(exe) = dict_str(dict, "CFBundleExecutable")
        && let Some(p) = child_ci(&macos, &exe)
        && p.is_file()
    {
        return Some(p);
    }
    if let Some(p) = child_ci(&macos, name).filter(|p| p.is_file()) {
        return Some(p);
    }
    // Fallback: the only (or first Mach-O) file in Contents/MacOS.
    let files: Vec<PathBuf> = std::fs::read_dir(&macos)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files
        .iter()
        .find(|p| !parse_macho(p).is_empty())
        .or_else(|| (files.len() == 1).then(|| &files[0]))
        .cloned()
}

fn find_icon(resources: &Path, dict: &Dictionary) -> Option<PathBuf> {
    let with_ext = |n: String| {
        if Path::new(&n).extension().is_some() { n } else { format!("{n}.icns") }
    };
    for key in ["CFBundleIconFile", "CFBundleIconName"] {
        if let Some(n) = dict_str(dict, key) {
            // The value may contain a sub path; only use the file name part.
            let n = n.rsplit(['/', '\\']).next().unwrap_or(&n).to_string();
            if let Some(p) = child_ci(resources, &with_ext(n)).filter(|p| p.is_file()) {
                return Some(p);
            }
        }
    }
    let mut icns: Vec<PathBuf> = std::fs::read_dir(resources)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && has_ext(p, "icns"))
        .collect();
    // Prefer names that look like the app icon, then larger files.
    icns.sort_by_key(|p| {
        let n = file_name_lower(p);
        let pref = if n.contains("appicon") || n == "icon.icns" || n == "app.icns" { 0 } else { 1 };
        let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        (pref, std::cmp::Reverse(size))
    });
    icns.into_iter().next()
}

// ---------------------------------------------------------------------------
// Mach-O
// ---------------------------------------------------------------------------

const MH_MAGIC: u32 = 0xfeed_face;
const MH_MAGIC_64: u32 = 0xfeed_facf;
const MH_CIGAM: u32 = 0xcefa_edfe;
const MH_CIGAM_64: u32 = 0xcffa_edfe;
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
const MAX_FAT_ARCHS: u32 = 30;

fn cpu_to_arch(cpu: u32) -> Arch {
    match cpu {
        0x0100_0007 => Arch::X86_64,
        0x0100_000c => Arch::Arm64,
        7 => Arch::I386,
        18 | 0x0100_0012 => Arch::PowerPc,
        other => Arch::Other(other),
    }
}

fn be32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(off..off.checked_add(4)?)?.try_into().ok()?))
}

fn le32(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off.checked_add(4)?)?.try_into().ok()?))
}

/// Parse the architectures of a thin or fat (universal) Mach-O file.
/// Returns an empty list for non-Mach-O files.
pub fn parse_macho(path: &Path) -> Vec<Arch> {
    let mut buf = Vec::with_capacity(1024);
    let Ok(file) = File::open(path) else { return Vec::new() };
    if file.take(8 + 32 * MAX_FAT_ARCHS as u64).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    parse_macho_bytes(&buf)
}

/// Whether the file starts with a Mach-O (thin or fat) magic.
pub fn is_macho(path: &Path) -> bool {
    !parse_macho(path).is_empty()
}

const MH_EXECUTE: u32 = 2;

/// Whether the file is a Mach-O main executable (MH_EXECUTE), not a dylib/bundle.
pub fn macho_is_executable(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut b = [0u8; 32];
    if f.read_exact(&mut b).is_err() {
        return false;
    }
    let filetype_at = |b: &[u8], little: bool| if little { le32(b, 12) } else { be32(b, 12) };
    match be32(&b, 0) {
        Some(MH_MAGIC | MH_MAGIC_64) => filetype_at(&b, false) == Some(MH_EXECUTE),
        Some(MH_CIGAM | MH_CIGAM_64) => filetype_at(&b, true) == Some(MH_EXECUTE),
        Some(m @ (FAT_MAGIC | FAT_MAGIC_64)) => {
            let n = be32(&b, 4).unwrap_or(0);
            if n == 0 || n >= MAX_FAT_ARCHS {
                return false;
            }
            // first slice's offset
            let off = if m == FAT_MAGIC { be32(&b, 16).map(u64::from) } else { be32(&b, 20).map(|hi| (hi as u64) << 32 | be32(&b, 24).unwrap_or(0) as u64) };
            let Some(off) = off else { return false };
            let mut h = [0u8; 16];
            if f.seek(std::io::SeekFrom::Start(off)).is_err() || f.read_exact(&mut h).is_err() {
                return false;
            }
            match be32(&h, 0) {
                Some(MH_MAGIC | MH_MAGIC_64) => filetype_at(&h, false) == Some(MH_EXECUTE),
                Some(MH_CIGAM | MH_CIGAM_64) => filetype_at(&h, true) == Some(MH_EXECUTE),
                _ => false,
            }
        }
        _ => false,
    }
}

fn parse_macho_bytes(b: &[u8]) -> Vec<Arch> {
    let Some(magic) = be32(b, 0) else { return Vec::new() };
    let mut archs = Vec::new();
    match magic {
        MH_MAGIC | MH_MAGIC_64 => archs.extend(be32(b, 4).map(cpu_to_arch)),
        MH_CIGAM | MH_CIGAM_64 => archs.extend(le32(b, 4).map(cpu_to_arch)),
        FAT_MAGIC | FAT_MAGIC_64 => {
            let n = be32(b, 4).unwrap_or(0);
            // 0xcafebabe is also the Java class file magic (there: version numbers,
            // usually >= 45) – only treat small counts as fat Mach-O.
            if n == 0 || n >= MAX_FAT_ARCHS {
                return Vec::new();
            }
            let entry = if magic == FAT_MAGIC_64 { 32 } else { 20 };
            for i in 0..n as usize {
                if let Some(cpu) = be32(b, 8 + i * entry) {
                    archs.push(cpu_to_arch(cpu));
                }
            }
        }
        _ => {}
    }
    let mut out: Vec<Arch> = Vec::new();
    for a in archs {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Kind detection
// ---------------------------------------------------------------------------

fn detect_kind(
    app_dir: &Path,
    contents: &Path,
    resources: &Path,
    dict: &Dictionary,
    name: &str,
    exes: Vec<(PathBuf, u64)>,
    rt: &crate::model::RuntimeScan,
) -> AppKind {
    if let Some(kind) = detect_electron(contents, resources) {
        return kind;
    }
    if !exes.is_empty() {
        return AppKind::WineWrapped { exes: rank_exes(app_dir, contents, resources, dict, exes) };
    }
    if let Some(kind) = detect_java(contents, resources, dict, name) {
        return kind;
    }
    if let Some((brain_dir, m)) = crate::pybrain::detect(resources) {
        return AppKind::PyBrain { brain_dir, package: m.package };
    }
    let frameworks = child_ci(contents, "Frameworks");
    let unity = resources.join("Data").join("Managed").is_dir()
        || resources.join("Data").join("il2cpp_data").is_dir()
        || frameworks.as_deref().and_then(|f| child_ci(f, "UnityPlayer.dylib")).is_some();
    if unity {
        return AppKind::Unity;
    }
    // A Mac shell around a portable core with a known entry point.
    if rt.python.as_ref().is_some_and(|p| p.entry.is_some() && !p.compiled_only) {
        return AppKind::CoreApp { lang: crate::model::CoreLang::Python };
    }
    if rt.node.as_ref().is_some_and(|n| n.entry.is_some()) {
        return AppKind::CoreApp { lang: crate::model::CoreLang::Node };
    }
    if is_python(resources) {
        return AppKind::Python;
    }
    AppKind::Native
}

fn detect_electron(contents: &Path, resources: &Path) -> Option<AppKind> {
    let frameworks = child_ci(contents, "Frameworks")?;
    let fw = child_ci(&frameworks, "Electron Framework.framework")?;
    let asar = child_ci(resources, "app.asar").filter(|p| p.is_file());
    let app_dir = child_ci(resources, "app").filter(|p| p.is_dir());
    let app_payload = asar.clone().or_else(|| app_dir.clone())?;

    // Search recursively: 7-Zip may have turned Versions/Current etc. into
    // tiny text files, so we cannot rely on symlinks.
    let version = WalkDir::new(&fw)
        .max_depth(6)
        .follow_links(false)
        .into_iter()
        .take(20_000)
        .flatten()
        .filter(|e| e.file_type().is_file() && e.file_name().eq_ignore_ascii_case("Info.plist"))
        .filter_map(|e| read_plist(e.path()))
        .find_map(|d| {
            dict_str(&d, "CFBundleShortVersionString").or_else(|| dict_str(&d, "CFBundleVersion"))
        });

    let mut native_roots = Vec::new();
    if let Some(unpacked) = child_ci(resources, "app.asar.unpacked") {
        native_roots.push(unpacked);
    }
    if let Some(d) = app_dir {
        native_roots.push(d);
    }
    let has_native_modules = native_roots.iter().any(|root| {
        WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .take(WALK_LIMIT)
            .flatten()
            .any(|e| e.file_type().is_file() && has_ext(e.path(), "node"))
    });

    Some(AppKind::Electron { version, app_payload, has_native_modules })
}

const EXCLUDED_EXE_DIRS: &[&str] = &[
    "windows/system32",
    "windows/syswow64",
    "drive_c/windows",
    "wine/lib",
    "wine/lib64",
    "/lib/wine/",
    "/windows/winsxs",
    "/windows/microsoft.net",
];

const EXCLUDED_EXE_NAMES: &[&str] = &[
    "setup",
    "redist",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dxwebsetup",
    "winemenubuilder",
    "wineboot",
    "winecfg",
    "regedit",
    "rundll",
    "msiexec",
    "notepad",
    "iexplore",
    "explorer.exe",
    "dotnetfx",
    "ndp4",
    "oalinst",
    "physx",
    "crashreporter",
    "crashhandler",
    "crashpad",
    "updater",
    "install",
];

fn is_relevant_exe(path: &Path) -> bool {
    let p = norm_lower(path);
    if EXCLUDED_EXE_DIRS.iter().any(|d| p.contains(d)) {
        return false;
    }
    let n = file_name_lower(path);
    if n.starts_with("unins") || n.starts_with("._") {
        return false;
    }
    !EXCLUDED_EXE_NAMES.iter().any(|x| n.contains(x))
}

/// Collect "Program Name and Path"-style hints from Wineskin/CrossOver plists.
fn wine_hints(contents: &Path, resources: &Path, dict: &Dictionary) -> Vec<String> {
    let mut dicts = vec![dict.clone()];
    if let Some(d) = child_ci(resources, "Info.plist").as_deref().and_then(read_plist) {
        dicts.push(d);
    }
    // Wineskin sometimes keeps extra copies like "Info.plist.backup".
    if let Ok(rd) = std::fs::read_dir(contents) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("info.plist") && n != "info.plist"
                && let Some(d) = read_plist(&e.path())
            {
                dicts.push(d);
            }
        }
    }
    let mut hints = Vec::new();
    for d in &dicts {
        for key in ["Program Name and Path", "Program Name", "CXExecutable", "WineProgramPath"] {
            if let Some(v) = dict_str(d, key) {
                let v = v.replace('\\', "/").to_lowercase();
                // Cut off arguments after ".exe".
                let v = match v.find(".exe") {
                    Some(i) => v[..i + 4].to_string(),
                    None => continue,
                };
                let v = v.trim_start_matches(['"', '/', ' ']).to_string();
                if !v.is_empty() {
                    hints.push(v);
                }
            }
        }
    }
    hints
}

fn rank_exes(
    _app_dir: &Path,
    contents: &Path,
    resources: &Path,
    dict: &Dictionary,
    mut exes: Vec<(PathBuf, u64)>,
) -> Vec<PathBuf> {
    let hints = wine_hints(contents, resources, dict);
    let score = |p: &Path| -> u8 {
        let n = norm_lower(p);
        if hints.iter().any(|h| n.ends_with(h.as_str())) {
            0
        } else if hints.iter().any(|h| {
            h.rsplit('/').next().is_some_and(|f| n.ends_with(&format!("/{f}")))
        }) {
            1
        } else if n.contains("drive_c/program files") {
            2
        } else {
            3
        }
    };
    exes.sort_by(|(a, sa), (b, sb)| score(a).cmp(&score(b)).then(sb.cmp(sa)));
    exes.into_iter().map(|(p, _)| p).collect()
}

fn detect_java(contents: &Path, resources: &Path, dict: &Dictionary, name: &str) -> Option<AppKind> {
    let java_dict = dict
        .get("JavaX")
        .and_then(Value::as_dictionary)
        .or_else(|| dict.get("Java").and_then(Value::as_dictionary));

    let jpackage_app = child_ci(contents, "app").filter(|p| p.is_dir());
    let cfg = jpackage_app.as_deref().and_then(read_jpackage_cfg);

    let candidate_dirs: Vec<PathBuf> = [
        child_ci(contents, "Java"),
        child_ci(resources, "Java"),
        jpackage_app.clone(),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_dir())
    .collect();

    let mut jars: Vec<PathBuf> = Vec::new();
    for d in &candidate_dirs {
        jars.extend(
            WalkDir::new(d)
                .max_depth(3)
                .follow_links(false)
                .into_iter()
                .take(50_000)
                .flatten()
                .filter(|e| e.file_type().is_file() && has_ext(e.path(), "jar"))
                .map(|e| e.into_path()),
        );
    }

    if jars.is_empty() && java_dict.is_none() && cfg.is_none() && dict.get("JVMMainClassName").is_none() {
        return None;
    }

    let main_class = dict_str(dict, "JVMMainClassName")
        .or_else(|| dict_str(dict, "MainClass"))
        .or_else(|| java_dict.and_then(|d| dict_str(d, "MainClass")))
        .or_else(|| cfg.as_ref().and_then(|c| c.main_class.clone()));

    let mut jvm_options = Vec::new();
    collect_options(dict.get("JVMOptions"), &mut jvm_options);
    if let Some(d) = java_dict {
        collect_options(d.get("VMOptions"), &mut jvm_options);
        collect_options(d.get("JVMOptions"), &mut jvm_options);
    }
    if let Some(c) = &cfg {
        jvm_options.extend(c.java_options.iter().cloned());
    }

    // Main jar: jpackage classpath > jar with Main-Class > single jar.
    let mut main_jar = cfg.as_ref().and_then(|c| {
        c.classpath.iter().find_map(|cp| {
            let file = cp.rsplit(['/', '\\']).next()?;
            jars.iter().find(|j| j.file_name().is_some_and(|f| f.eq_ignore_ascii_case(file))).cloned()
        })
    });
    if main_jar.is_none() {
        let name_l = name.to_lowercase();
        let mut sorted = jars.clone();
        // Check jars named like the app first; limit manifest reads.
        sorted.sort_by_key(|j| !file_name_lower(j).contains(&name_l));
        main_jar = sorted.into_iter().take(60).find(|j| jar_main_class(j).is_some());
    }
    if main_jar.is_none() && jars.len() == 1 {
        main_jar = jars.first().cloned();
    }

    let jar_dir = main_jar
        .as_ref()
        .and_then(|j| j.parent().map(Path::to_path_buf))
        .or_else(|| jars.first().and_then(|j| j.parent().map(Path::to_path_buf)))
        .or_else(|| candidate_dirs.first().cloned())
        .unwrap_or_else(|| resources.join("Java"));

    let main_class = main_class.or_else(|| main_jar.as_deref().and_then(jar_main_class));

    Some(AppKind::Java { jar_dir, main_jar, main_class, jvm_options })
}

fn collect_options(v: Option<&Value>, out: &mut Vec<String>) {
    match v {
        Some(Value::String(s)) => out.extend(s.split_whitespace().map(str::to_string)),
        Some(Value::Array(a)) => out.extend(
            a.iter()
                .filter_map(Value::as_string)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        ),
        _ => {}
    }
}

#[derive(Default)]
struct JpackageCfg {
    main_class: Option<String>,
    classpath: Vec<String>,
    java_options: Vec<String>,
}

fn read_jpackage_cfg(app_dir: &Path) -> Option<JpackageCfg> {
    let cfg_path = std::fs::read_dir(app_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_file() && has_ext(p, "cfg"))?;
    let mut text = String::new();
    File::open(&cfg_path).ok()?.take(256 * 1024).read_to_string(&mut text).ok()?;
    let mut cfg = JpackageCfg::default();
    for line in text.lines() {
        let line = line.trim();
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "app.mainclass" => cfg.main_class = Some(v.to_string()),
            "app.classpath" => cfg.classpath.extend(
                v.split([';', ':'])
                    .map(str::trim)
                    .filter(|s| s.to_lowercase().ends_with(".jar"))
                    .map(str::to_string),
            ),
            "java-options" => cfg.java_options.push(v.to_string()),
            _ => {}
        }
    }
    Some(cfg)
}

/// Read `Main-Class` from a jar's META-INF/MANIFEST.MF.
fn jar_main_class(jar: &Path) -> Option<String> {
    let file = File::open(jar).ok()?;
    read_manifest_main_class(file)
}

fn read_manifest_main_class<R: Read + Seek>(reader: R) -> Option<String> {
    let mut zip = zip::ZipArchive::new(reader).ok()?;
    let entry = zip.by_name("META-INF/MANIFEST.MF").ok()?;
    let mut text = String::new();
    entry.take(256 * 1024).read_to_string(&mut text).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.trim().eq_ignore_ascii_case("Main-Class") && !v.trim().is_empty())
            .then(|| v.trim().to_string())
    })
}

fn is_python(resources: &Path) -> bool {
    if child_ci(resources, "__boot__.py").is_some() {
        return true;
    }
    let Some(lib) = child_ci(resources, "lib") else { return false };
    std::fs::read_dir(lib).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("python") && (n.ends_with(".zip") || e.path().is_dir())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macho_thin_and_fat() {
        let thin = [0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0x00, 0x00, 0x01];
        assert_eq!(parse_macho_bytes(&thin), vec![Arch::Arm64]);
        let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
        fat.extend([0x01, 0, 0, 0x07]);
        fat.extend([0u8; 16]);
        fat.extend([0x01, 0, 0, 0x0c]);
        fat.extend([0u8; 16]);
        assert_eq!(parse_macho_bytes(&fat), vec![Arch::X86_64, Arch::Arm64]);
        // Java class file (major version 52)
        let java = [0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 52];
        assert!(parse_macho_bytes(&java).is_empty());
        assert!(parse_macho_bytes(&[1, 2]).is_empty());
    }
}
