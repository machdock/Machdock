//! Installing, listing, launching and uninstalling apps converted by Machdock.

use crate::model::{AppInfo, AppKind, InstalledApp, Progress};
use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const PROG_ID: &str = "Machdock.dmg";

// ---------------------------------------------------------------------------
// Paths & helpers
// ---------------------------------------------------------------------------

fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Portable mode: Machdock runs from anywhere but its installed location. Apps then go to
/// `Installed_Apps` next to the exe (if that folder can be created), so everything stays together.
pub fn portable_root() -> Option<PathBuf> {
    if is_running_installed() { return None; }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("Installed_Apps");
    fs::create_dir_all(&dir).ok()?;
    // make sure we can actually write there (e.g. not under Program Files)
    let probe = dir.join(".write-test");
    fs::write(&probe, b"").ok()?;
    let _ = fs::remove_file(&probe);
    Some(dir)
}

/// Where apps are installed: `Installed_Apps` next to a portable Machdock.exe,
/// otherwise %LOCALAPPDATA%\Machdock\Apps (created if missing).
pub fn apps_root() -> PathBuf {
    if let Some(p) = portable_root() { return p; }
    let p = local_appdata().join("Machdock").join("Apps");
    let _ = fs::create_dir_all(&p);
    p
}

pub(crate) fn cache_dir() -> PathBuf {
    if let Some(p) = portable_root() {
        let c = p.join(".cache");
        if fs::create_dir_all(&c).is_ok() { return c; }
    }
    let p = local_appdata().join("Machdock").join("Cache");
    let _ = fs::create_dir_all(&p);
    p
}

fn start_menu_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Machdock"))
}

/// Stable id: only [A-Za-z0-9._-].
fn sanitize_id(s: &str) -> String {
    let id: String = s
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let id = id.trim_matches(|c| c == '.' || c == '_').to_string();
    if id.is_empty() { "app".into() } else { id }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Safe file name (keeps Unicode, removes characters Windows forbids).
fn sanitize_file_name(s: &str) -> String {
    let n: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    let n = n.trim().trim_end_matches(['.', ' ']).to_string();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if n.is_empty() || reserved.contains(&n.to_uppercase().as_str()) {
        "App".into()
    } else {
        n
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn dir_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Recursively copies `src` (file or dir) to `dst`. Symlinks are resolved where possible.
fn copy_all(src: &Path, dst: &Path) -> Result<()> {
    copy_tree(src, dst, 0)
}

/// A folder that stands for another one (junction or folder link).
fn is_junction(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x400 != 0)
}

fn copy_tree(src: &Path, dst: &Path, depth: u32) -> Result<()> {
    let meta = fs::metadata(src).with_context(|| crate::tf!("Nicht lesbar: {}", src.display()))?;
    if meta.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)
            .with_context(|| crate::tf!("Kopieren fehlgeschlagen: {}", src.display()))?;
        return Ok(());
    }
    fs::create_dir_all(dst)?;
    for entry in walkdir::WalkDir::new(src).min_depth(1) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let Ok(rel) = entry.path().strip_prefix(src) else { continue };
        let target = dst.join(rel);
        // follows symlinks; broken links are skipped
        let Ok(m) = fs::metadata(entry.path()) else { continue };
        if m.is_dir() {
            fs::create_dir_all(&target)?;
            // a linked folder (framework "Versions/Current") is not walked into: copy what it shows
            if entry.path_is_symlink() || is_junction(entry.path()) {
                if depth < 8 {
                    copy_tree(entry.path(), &target, depth + 1)?;
                }
            }
        } else if m.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &target).with_context(|| {
                crate::tf!("Kopieren fehlgeschlagen: {}", entry.path().display())
            })?;
        }
    }
    Ok(())
}

fn read_manifest(dir: &Path) -> Option<InstalledApp> {
    let text = fs::read_to_string(dir.join("manifest.json")).ok()?;
    serde_json::from_str(&text).ok()
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// Installs an analysed app. Electron/Java/Wine apps only.
pub fn install(app: &AppInfo, progress: &dyn Fn(Progress)) -> Result<InstalledApp> {
    let id = sanitize_id(app.bundle_id.as_deref().unwrap_or(&app.name));
    let display_name = sanitize_file_name(&app.name);
    let root = apps_root();
    let final_dir = root.join(&id);

    if final_dir.exists() {
        match read_manifest(&final_dir) {
            Some(m) if m.id == id => {}
            _ => bail!("{}", crate::tf!(
                "Der Ordner {} existiert bereits, gehört aber zu keiner Machdock-Installation \
                 von „{}“. Bitte entferne ihn manuell.",
                final_dir.display(),
                app.name
            )),
        }
    }

    let staging = root.join(format!(".staging-{id}"));
    if staging.exists() {
        fs::remove_dir_all(&staging).context(crate::i18n::tr("Alter Zwischenordner konnte nicht entfernt werden"))?;
    }
    fs::create_dir_all(&staging).context(crate::i18n::tr("Installationsordner konnte nicht angelegt werden"))?;

    let result = install_into(app, &id, &display_name, &staging, &final_dir, progress);
    let (launch_target, launch_args) = match result {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    // icon
    let mut icon_ico = None;
    if let Some(img) = &app.icon {
        let ico = staging.join("icon.ico");
        if crate::icon::write_ico(img, &ico).is_ok() {
            icon_ico = Some(final_dir.join("icon.ico"));
        }
    }

    // swap staging -> final
    progress(Progress::Status(crate::i18n::tr("Installation wird abgeschlossen …").into()));
    if final_dir.exists() {
        if let Err(e) = fs::remove_dir_all(&final_dir) {
            let _ = fs::remove_dir_all(&staging);
            return Err(anyhow!("{}", crate::tf!("Die vorherige Installation konnte nicht ersetzt werden (läuft die App noch?): {}", e)));
        }
    }
    fs::rename(&staging, &final_dir).context(crate::i18n::tr("Installationsordner konnte nicht verschoben werden"))?;

    let mut installed = InstalledApp {
        id: id.clone(),
        name: app.name.clone(),
        version: app.version.clone(),
        kind: if crate::coreapp::has_own_window(app) { crate::i18n::tr("Python-App mit eigenem Fenster").into() } else { app.kind.label().to_string() },
        install_dir: final_dir.clone(),
        launch_target,
        launch_args,
        shortcut: None,
        icon_ico,
        installed_at: now_rfc3339(),
    };

    progress(Progress::Status(crate::i18n::tr("Startmenü-Verknüpfung wird erstellt …").into()));
    installed.shortcut = create_shortcut(&installed, &display_name).ok();

    progress(Progress::Status(crate::i18n::tr("Programm wird in Windows registriert …").into()));
    let _ = register_uninstall(&installed);

    let json = serde_json::to_string_pretty(&installed)?;
    fs::write(final_dir.join("manifest.json"), json).context(crate::i18n::tr("manifest.json konnte nicht geschrieben werden"))?;

    progress(Progress::Fraction(1.0));
    progress(Progress::Status(crate::tf!("„{}“ wurde installiert.", app.name)));
    Ok(installed)
}

/// Fills `staging` and returns (launch_target, launch_args) with paths relative to `final_dir`.
fn install_into(
    app: &AppInfo,
    _id: &str,
    display_name: &str,
    staging: &Path,
    final_dir: &Path,
    progress: &dyn Fn(Progress),
) -> Result<(PathBuf, String)> {
    match &app.kind {
        AppKind::Electron { version, app_payload, .. } => {
            let Some(ver) = version.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
                bail!("{}", crate::tf!(
                    "Die Electron-Version von „{}“ konnte nicht ermittelt werden. \
                     Bitte gib die Version manuell an.",
                    app.name
                ));
            };
            install_electron(app, ver, app_payload, display_name, staging, final_dir, progress)
        }
        AppKind::Java { jar_dir, main_jar, main_class, jvm_options } => install_java(
            jar_dir,
            main_jar.as_deref(),
            main_class.as_deref(),
            jvm_options,
            staging,
            final_dir,
            progress,
        ),
        AppKind::WineWrapped { exes } => {
            let exe = exes.first().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Keine Windows-EXE im Paket gefunden.")))?;
            let parent = exe.parent().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Ungültiger EXE-Pfad.")))?;
            let file = exe.file_name().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Ungültiger EXE-Pfad.")))?;
            progress(Progress::Status(crate::i18n::tr("Programmdateien werden kopiert …").into()));
            copy_all(parent, &staging.join("app"))?;
            Ok((final_dir.join("app").join(file), String::new()))
        }
        // Python brain + Mac UI shell: install the brain, Machdock draws the window (`--brain-app`).
        AppKind::PyBrain { brain_dir, .. } => {
            let text = fs::read_to_string(brain_dir.join("manifest.json")).context(crate::i18n::tr("brain/manifest.json fehlt"))?;
            let m = crate::pybrain::parse_manifest(&text)?;
            crate::pybrain::install(&app.name, brain_dir, &m, staging, &cache_dir(), progress)?;
            Ok((machdock_exe_path()?, format!("--brain-app \"{}\"", final_dir.display())))
        }
        // Cross-platform GUI (Tk, Qt, …): the app opens its original windows itself.
        AppKind::CoreApp { .. } if crate::coreapp::has_own_window(app) => {
            crate::coreapp::install(app, staging, final_dir, &cache_dir(), progress)?;
            crate::coreapp::direct_launch(staging, final_dir)
        }
        AppKind::CoreApp { .. } => crate::coreapp::install(app, staging, final_dir, &cache_dir(), progress)
            .map(|()| (machdock_exe_path().unwrap_or_default(), format!("--core-app \"{}\"", final_dir.display()))),
        // Native Mac apps: keep the bundle and start it through the Machdock runtime (`machdock --run`).
        _ => {
            let bundle_name = format!("{display_name}.app");
            progress(Progress::Status(crate::i18n::tr("Mac-App wird kopiert …").into()));
            copy_all(&app.bundle_path, &staging.join(&bundle_name))?;
            Ok((machdock_exe_path()?, format!("--run \"{}\"", final_dir.join(&bundle_name).display())))
        }
    }
}

/// The Machdock exe shortcuts should start: the installed copy unless running portable.
fn machdock_exe_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().context(crate::i18n::tr("Eigener Programmpfad unbekannt"))?;
    if portable_root().is_some() {
        return Ok(exe);
    }
    let installed = self_install_dir().join("machdock.exe");
    Ok(if installed.exists() { installed } else { exe })
}

// --- Electron --------------------------------------------------------------

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("Machdock")
        .build()
        .into()
}

fn fetch_text(url: &str) -> Result<String> {
    let mut resp = http_agent()
        .get(url)
        .call()
        .with_context(|| crate::tf!("Download fehlgeschlagen: {}", url))?;
    Ok(resp.body_mut().read_to_string()?)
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
    Ok(hex(&h.finalize()))
}

fn download_file(url: &str, dest: &Path, progress: &dyn Fn(Progress)) -> Result<()> {
    let part = dest.with_extension("part");
    let mut resp = http_agent()
        .get(url)
        .call()
        .with_context(|| crate::tf!("Download fehlgeschlagen: {}", url))?;
    let total = resp.body().content_length();
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let mut out = fs::File::create(&part).context(crate::i18n::tr("Cache-Datei konnte nicht angelegt werden"))?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done: u64 = 0;
    let mut last = -1i32;
    loop {
        let n = reader.read(&mut buf).context(crate::i18n::tr("Download abgebrochen"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        done += n as u64;
        if let Some(t) = total.filter(|t| *t > 0) {
            let pct = (done * 100 / t) as i32;
            if pct != last {
                last = pct;
                progress(Progress::Fraction((done as f32 / t as f32).min(1.0)));
            }
        }
    }
    out.flush()?;
    drop(out);
    if let Some(t) = total {
        if done != t {
            let _ = fs::remove_file(&part);
            bail!("{}", crate::tf!("Download unvollständig ({} von {} Bytes).", done, t));
        }
    }
    let _ = fs::remove_file(dest);
    fs::rename(&part, dest)?;
    Ok(())
}

/// Unpack a zip (the Electron runtime) with the built-in zip reader; paths are sanitised by `enclosed_name`.
fn extract_zip(archive: &Path, out_dir: &Path) -> Result<()> {
    let f = fs::File::open(archive).with_context(|| crate::tf!("{} konnte nicht geöffnet werden", archive.display()))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).context(crate::i18n::tr("Electron-Archiv ist beschädigt"))?;
    z.extract(out_dir).context(crate::i18n::tr("Entpacken des Electron-Archivs fehlgeschlagen"))?;
    Ok(())
}

fn install_electron(
    app: &AppInfo,
    ver: &str,
    app_payload: &Path,
    display_name: &str,
    staging: &Path,
    final_dir: &Path,
    progress: &dyn Fn(Progress),
) -> Result<(PathBuf, String)> {
    let ver = ver.trim_start_matches('v');
    if !ver.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
        bail!("{}", crate::tf!("Ungültige Electron-Version: {}", ver));
    }
    let zip_name = format!("electron-v{ver}-win32-x64.zip");
    let base = format!("https://github.com/electron/electron/releases/download/v{ver}");

    progress(Progress::Status(crate::tf!("Prüfsummen für Electron {} werden geladen …", ver)));
    let sums = fetch_text(&format!("{base}/SHASUMS256.txt"))?;
    let expected = sums
        .lines()
        .find_map(|l| {
            let mut it = l.split_whitespace();
            let h = it.next()?;
            let f = it.next()?.trim_start_matches('*');
            (f == zip_name).then(|| h.to_lowercase())
        })
        .ok_or_else(|| anyhow!("{}", crate::tf!("Keine Prüfsumme für {} gefunden.", zip_name)))?;

    let zip = cache_dir().join(&zip_name);
    let cached_ok = zip.exists() && sha256_file(&zip).map(|h| h == expected).unwrap_or(false);
    if !cached_ok {
        progress(Progress::Status(crate::tf!("Electron {} für Windows wird heruntergeladen …", ver)));
        download_file(&format!("{base}/{zip_name}"), &zip, progress)?;
        progress(Progress::Status(crate::i18n::tr("Prüfsumme wird überprüft …").into()));
        let got = sha256_file(&zip)?;
        if got != expected {
            let _ = fs::remove_file(&zip);
            bail!("{}", crate::i18n::tr("Prüfsumme des Electron-Downloads stimmt nicht überein – Download verworfen."));
        }
    }

    progress(Progress::Status(crate::i18n::tr("Electron wird entpackt …").into()));
    extract_zip(&zip, staging)?;

    let res = staging.join("resources");
    fs::create_dir_all(&res)?;
    let _ = fs::remove_file(res.join("default_app.asar"));

    progress(Progress::Status(crate::i18n::tr("App-Dateien werden kopiert …").into()));
    let payload_name = app_payload.file_name().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Ungültiger App-Pfad.")))?;
    copy_all(app_payload, &res.join(payload_name))?;
    let unpacked = app_payload.with_file_name("app.asar.unpacked");
    if app_payload.extension().is_some_and(|e| e.eq_ignore_ascii_case("asar")) && unpacked.is_dir() {
        copy_all(&unpacked, &res.join("app.asar.unpacked"))?;
    }

    // extra resources some apps load at runtime
    let mac_res = app
        .bundle_path
        .join("Contents")
        .join("Resources");
    let mac_res = if mac_res.is_dir() {
        mac_res
    } else {
        app_payload.parent().map(Path::to_path_buf).unwrap_or(mac_res)
    };
    if let Ok(rd) = fs::read_dir(&mac_res) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if lower.ends_with(".lproj")
                || lower.ends_with(".icns")
                || lower.starts_with("app")
                || lower.starts_with('.')
                || lower == "_codesignature"
                || lower.ends_with(".asar") && lower.contains("default_app")
            {
                continue;
            }
            let dst = res.join(&name);
            if dst.exists() {
                continue;
            }
            let _ = copy_all(&e.path(), &dst);
        }
    }

    let exe_name = format!("{display_name}.exe");
    let src_exe = staging.join("electron.exe");
    if !src_exe.exists() {
        bail!("{}", crate::i18n::tr("electron.exe fehlt im heruntergeladenen Archiv."));
    }
    fs::rename(&src_exe, staging.join(&exe_name)).context(crate::i18n::tr("electron.exe konnte nicht umbenannt werden"))?;
    Ok((final_dir.join(exe_name), String::new()))
}

// --- Java ------------------------------------------------------------------

/// Finds javaw.exe (JAVA_HOME, PATH, common install dirs; newest first).
pub fn find_java() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let p = PathBuf::from(home).join("bin").join("javaw.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join("javaw.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut roots = Vec::new();
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            let pf = PathBuf::from(pf);
            for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "BellSoft", "Amazon Corretto", "Semeru"] {
                roots.push(pf.join(vendor));
            }
        }
    }
    let mut candidates = Vec::new();
    for r in roots {
        let Ok(rd) = fs::read_dir(&r) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if r.ends_with("Microsoft") && !name.starts_with("jdk") {
                continue;
            }
            let p = e.path().join("bin").join("javaw.exe");
            if p.is_file() {
                candidates.push((name, p));
            }
        }
    }
    candidates.sort_by(|a, b| natural_cmp(&b.0, &a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

/// Compares strings treating digit runs as numbers (jdk-21 > jdk-8).
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(s: &str) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        let mut num = String::new();
        let mut txt = String::new();
        for c in s.chars() {
            if c.is_ascii_digit() {
                if !txt.is_empty() {
                    out.push((0, std::mem::take(&mut txt)));
                }
                num.push(c);
            } else {
                if !num.is_empty() {
                    out.push((num.parse().unwrap_or(0), String::new()));
                    num.clear();
                }
                txt.push(c);
            }
        }
        if !num.is_empty() {
            out.push((num.parse().unwrap_or(0), String::new()));
        }
        if !txt.is_empty() {
            out.push((0, txt));
        }
        out
    }
    key(a).cmp(&key(b))
}

fn quote_arg(s: &str) -> String {
    if !s.is_empty() && !s.contains([' ', '\t', '"']) {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('"', "\\\""))
    }
}

fn install_java(
    jar_dir: &Path,
    main_jar: Option<&Path>,
    main_class: Option<&str>,
    jvm_options: &[String],
    staging: &Path,
    final_dir: &Path,
    progress: &dyn Fn(Progress),
) -> Result<(PathBuf, String)> {
    let java = find_java().ok_or_else(|| {
        anyhow!("{}", crate::i18n::tr("Java wurde nicht gefunden. Installiere es z. B. mit winget (Microsoft.OpenJDK.21)."))
    })?;
    progress(Progress::Status(crate::i18n::tr("Java-Dateien werden kopiert …").into()));
    copy_all(jar_dir, &staging.join("app"))?;
    let app_dir = final_dir.join("app");
    let app_dir_s = app_dir.to_string_lossy().to_string();

    let opts: Vec<String> = jvm_options
        .iter()
        .map(|o| o.trim())
        .filter(|o| {
            !o.is_empty()
                && !o.starts_with("-Xdock")
                && !o.starts_with("-XstartOnFirstThread")
                && !o.starts_with("-Dapple.")
                && !o.starts_with("-Dcom.apple.")
        })
        .map(|o| {
            quote_arg(
                &o.replace("$JAVAROOT", &app_dir_s)
                    .replace("$APP_ROOT", &final_dir.to_string_lossy()),
            )
        })
        .collect();
    let mut parts: Vec<String> = Vec::new();
    if let Some(mc) = main_class.map(str::trim).filter(|m| !m.is_empty()) {
        parts.push("-cp".into());
        parts.push(format!("\"{}\\*\"", app_dir_s));
        parts.extend(opts);
        parts.push(mc.to_string());
    } else if let Some(jar) = main_jar {
        let rel = jar
            .strip_prefix(jar_dir)
            .map(Path::to_path_buf)
            .or_else(|_| jar.file_name().map(PathBuf::from).ok_or(()))
            .map_err(|_| anyhow!("{}", crate::i18n::tr("Ungültiger Pfad zur Haupt-JAR.")))?;
        parts.extend(opts);
        parts.push("-jar".into());
        parts.push(format!("\"{}\"", app_dir.join(rel).display()));
    } else {
        bail!("{}", crate::i18n::tr("Weder Hauptklasse noch ausführbare JAR gefunden – die App kann nicht gestartet werden."));
    }
    let args = parts.join(" ");
    Ok((java, args))
}

// --- Shortcut & registry ---------------------------------------------------

fn create_shortcut(app: &InstalledApp, display_name: &str) -> Result<PathBuf> {
    let dir = start_menu_dir().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Startmenü-Ordner nicht gefunden.")))?;
    fs::create_dir_all(&dir)?;
    let lnk = dir.join(format!("{display_name}.lnk"));
    // mslnk unwraps on non-UTF-8 paths; guard against that.
    if app.launch_target.to_str().is_none() || lnk.to_str().is_none() {
        bail!("{}", crate::i18n::tr("Pfad enthält ungültige Zeichen."));
    }
    let mut sl = mslnk::ShellLink::new(&app.launch_target)
        .map_err(|e| anyhow!("{}", crate::tf!("Verknüpfung fehlgeschlagen: {}", format!("{:?}", e))))?;
    if !app.launch_args.is_empty() {
        sl.set_arguments(Some(app.launch_args.clone()));
    }
    let wd = working_dir(app);
    sl.set_working_dir(Some(wd.to_string_lossy().to_string()));
    let icon = app
        .icon_ico
        .clone()
        .unwrap_or_else(|| app.launch_target.clone());
    sl.set_icon_location(Some(icon.to_string_lossy().to_string()));
    sl.set_name(Some(app.name.clone()));
    sl.create_lnk(&lnk)
        .map_err(|e| anyhow!("{}", crate::tf!("Verknüpfung konnte nicht gespeichert werden: {}", format!("{:?}", e))))?;
    Ok(lnk)
}

/// The Machdock.exe that manages `app`: the portable exe for apps in its `Installed_Apps`,
/// otherwise the installed copy (falling back to the running exe).
fn machdock_exe_for(app: &InstalledApp) -> Result<PathBuf> {
    let cur = std::env::current_exe()?;
    if let Some(root) = portable_root() {
        if app.install_dir.starts_with(&root) { return Ok(cur); }
    }
    let installed = self_install_dir().join("machdock.exe");
    Ok(if installed.exists() { installed } else { cur })
}

fn register_uninstall(app: &InstalledApp) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(format!(r"{UNINSTALL_KEY}\Machdock.{}", app.id))?;
    let exe = machdock_exe_for(app)?;
    key.set_value("DisplayName", &app.name)?;
    key.set_value("DisplayVersion", &app.version.clone().unwrap_or_default())?;
    key.set_value("Publisher", &"Machdock (macOS-Port)")?;
    let icon = app.icon_ico.clone().unwrap_or_else(|| app.launch_target.clone());
    key.set_value("DisplayIcon", &icon.to_string_lossy().to_string())?;
    key.set_value("InstallLocation", &app.install_dir.to_string_lossy().to_string())?;
    key.set_value(
        "UninstallString",
        &format!("\"{}\" --uninstall {}", exe.display(), app.id),
    )?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let kb = (dir_size(&app.install_dir) / 1024).min(u32::MAX as u64) as u32;
    key.set_value("EstimatedSize", &kb)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// List / uninstall / launch
// ---------------------------------------------------------------------------

/// All apps installed by Machdock, sorted by name.
pub fn list_installed() -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = fs::read_dir(apps_root())
        .map(|rd| {
            rd.flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(|e| read_manifest(&e.path()))
                .collect()
        })
        .unwrap_or_default();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Removes an installed app (folder, shortcut, uninstall entry). Missing pieces are ignored.
pub fn uninstall(id: &str) -> Result<()> {
    if !valid_id(id) {
        bail!("{}", crate::tf!("Ungültige App-ID: {}", id));
    }
    let dir = apps_root().join(id);
    let manifest = read_manifest(&dir);

    if let Some(lnk) = manifest.as_ref().and_then(|m| m.shortcut.clone()) {
        let _ = fs::remove_file(lnk);
    }
    if let Some(sm) = start_menu_dir() {
        // remove the folder only if it is empty now
        let _ = fs::remove_dir(sm);
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"{UNINSTALL_KEY}\Machdock.{id}"));

    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| {
            anyhow!("{}", crate::tf!("Der App-Ordner konnte nicht gelöscht werden (läuft die App noch?): {}", e))
        })?;
    }
    Ok(())
}

fn working_dir(app: &InstalledApp) -> PathBuf {
    if app.launch_target == app.install_dir.join("python").join("pythonw.exe") || app.launch_args.starts_with("--run") || app.launch_args.starts_with("--core-app") {
        return app.install_dir.clone();
    }
    let app_dir = app.install_dir.join("app");
    if !app.launch_target.starts_with(&app.install_dir) && app_dir.is_dir() {
        // e.g. Java: javaw.exe lives outside the install dir
        return app_dir;
    }
    app.launch_target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| app.install_dir.clone())
}

/// Starts an installed app detached from Machdock.
pub fn launch(app: &InstalledApp) -> Result<()> {
    if !app.launch_target.exists() {
        bail!("{}", crate::tf!("Programmdatei nicht gefunden: {}", app.launch_target.display()));
    }
    let mut cmd = Command::new(&app.launch_target);
    if !app.launch_args.trim().is_empty() {
        cmd.raw_arg(&app.launch_args);
    }
    cmd.current_dir(working_dir(app))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .with_context(|| crate::tf!("„{}“ konnte nicht gestartet werden", app.name))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// .dmg file association (per user)
// ---------------------------------------------------------------------------

fn notify_assoc_changed() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    // SAFETY: documented call with null item pointers for SHCNE_ASSOCCHANGED.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        );
    }
}

/// Makes Machdock the handler for .dmg files (HKCU only).
pub fn register_dmg_association(exe: &Path) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let exe_s = exe.to_string_lossy();
    let (ext, _) = hkcu
        .create_subkey(r"Software\Classes\.dmg")
        .context(crate::i18n::tr("Registrierung für .dmg fehlgeschlagen"))?;
    ext.set_value("", &PROG_ID)?;
    let (prog, _) = hkcu.create_subkey(format!(r"Software\Classes\{PROG_ID}"))?;
    prog.set_value("", &"macOS-Disk-Image")?;
    let (icon, _) = prog.create_subkey("DefaultIcon")?;
    icon.set_value("", &format!("\"{exe_s}\",0"))?;
    let (cmd, _) = prog.create_subkey(r"shell\open\command")?;
    cmd.set_value("", &format!("\"{exe_s}\" \"%1\""))?;
    notify_assoc_changed();
    Ok(())
}

/// Removes Machdock's .dmg association (only if it still points to Machdock).
pub fn unregister_dmg_association() -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(ext) = hkcu.open_subkey_with_flags(r"Software\Classes\.dmg", winreg::enums::KEY_ALL_ACCESS) {
        let cur: String = ext.get_value("").unwrap_or_default();
        if cur == PROG_ID {
            let _ = ext.delete_value("");
        }
    }
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    notify_assoc_changed();
    Ok(())
}

/// Whether .dmg files are associated with Machdock (per-user registration).
pub fn is_dmg_associated() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(ext) = hkcu.open_subkey(r"Software\Classes\.dmg") else { return false };
    let cur: String = ext.get_value("").unwrap_or_default();
    cur == PROG_ID
        && hkcu
            .open_subkey(format!(r"Software\Classes\{PROG_ID}\shell\open\command"))
            .is_ok()
}

// ---------------------------------------------------------------------------
// Installing Machdock itself
// ---------------------------------------------------------------------------

const SELF_KEY: &str = "Machdock";

/// %LOCALAPPDATA%\Programs\Machdock
pub fn self_install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("Machdock")
}

/// Whether this start is meant to install Machdock: `--setup`, or the program file is named like a setup
/// program (`Machdock-Setup.exe`).
pub fn is_setup_start(args: &[String]) -> bool {
    args.iter().any(|a| a == "--setup") || std::env::current_exe().is_ok_and(|e| is_setup_name(&e))
}

fn is_setup_name(exe: &Path) -> bool {
    exe.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_ascii_lowercase().contains("setup"))
}

/// Whether the running exe is the installed copy.
pub fn is_running_installed() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let target = self_install_dir().join("machdock.exe");
    match (fs::canonicalize(&exe), fs::canonicalize(&target)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Copies the running exe to %LOCALAPPDATA%\Programs\Machdock, creates a Start menu
/// shortcut, an entry in "Apps & Features" and the .dmg association.
/// Returns the installed exe path.
pub fn install_self() -> Result<PathBuf> {
    let exe = std::env::current_exe().context(crate::i18n::tr("Eigener Programmpfad unbekannt"))?;
    let dir = self_install_dir();
    fs::create_dir_all(&dir).context(crate::i18n::tr("Installationsordner konnte nicht angelegt werden"))?;
    let target = dir.join("machdock.exe");
    if !is_running_installed() {
        fs::copy(&exe, &target).with_context(|| crate::tf!("Kopieren nach {} fehlgeschlagen", target.display()))?;
        // Bundle a portable 7-Zip if one sits next to us.
        if let Some(src_dir) = exe.parent() {
            for f in ["7z.exe", "7z.dll"] {
                let p = src_dir.join(f);
                if p.exists() {
                    let _ = fs::copy(&p, dir.join(f));
                }
            }
        }
    }

    // Start menu shortcut.
    if let Some(sm) = start_menu_dir().and_then(|d| d.parent().map(Path::to_path_buf)) {
        let lnk = sm.join("Machdock.lnk");
        if let Some(t) = target.to_str() {
            if let Ok(mut sl) = mslnk::ShellLink::new(t) {
                sl.set_working_dir(Some(dir.to_string_lossy().to_string()));
                sl.set_icon_location(Some(t.to_string()));
                sl.set_name(Some("Mac-Apps unter Windows öffnen".to_string()));
                let _ = sl.create_lnk(&lnk);
            }
        }
    }

    // "Apps & Features" entry.
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(format!(r"{UNINSTALL_KEY}\{SELF_KEY}"))
        .context(crate::i18n::tr("Eintrag in den Windows-Einstellungen konnte nicht angelegt werden"))?;
    let t = target.to_string_lossy().to_string();
    key.set_value("DisplayName", &"Machdock")?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("Publisher", &"Machdock")?;
    key.set_value("DisplayIcon", &format!("\"{t}\",0"))?;
    key.set_value("InstallLocation", &dir.to_string_lossy().to_string())?;
    key.set_value("UninstallString", &format!("\"{t}\" --uninstall-self"))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    let kb = fs::metadata(&target).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    key.set_value("EstimatedSize", &kb)?;

    register_dmg_association(&target)?;
    for a in list_installed() {
        let _ = register_uninstall(&a);
    }
    Ok(target)
}

/// Removes Machdock itself (installed apps stay unless `with_apps`).
pub fn uninstall_self(with_apps: bool) -> Result<()> {
    if with_apps {
        for a in list_installed() {
            let _ = uninstall(&a.id);
        }
    }
    let _ = unregister_dmg_association();
    if let Some(sm) = start_menu_dir().and_then(|d| d.parent().map(Path::to_path_buf)) {
        let _ = fs::remove_file(sm.join("Machdock.lnk"));
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"{UNINSTALL_KEY}\{SELF_KEY}"));
    let dir = self_install_dir();
    if is_running_installed() {
        // A running exe can't delete itself: remove the folder after we exit.
        let cmd = format!(
            "ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"{}\"",
            dir.display()
        );
        let _ = Command::new("cmd").raw_arg(format!("/c {cmd}")).creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS).spawn();
    } else {
        let _ = fs::remove_dir_all(&dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_format() {
        let s = now_rfc3339();
        assert_eq!(s.len(), 20);
        assert!(s.starts_with("20"));
    }

    #[test]
    fn ids() {
        assert_eq!(sanitize_id("com.foo.Bar App"), "com.foo.Bar_App");
        assert!(!valid_id("..\\x"));
        assert_eq!(sanitize_file_name("A/B:C"), "ABC");
    }

    #[test]
    fn setup_program_is_known_by_its_name() {
        assert!(is_setup_name(Path::new(r"C:\Users\x\Downloads\Machdock-Setup.exe")));
        assert!(is_setup_name(Path::new("machdock-SETUP (1).exe")));
        assert!(!is_setup_name(Path::new(r"C:\Setup\Machdock.exe")));
    }

    #[test]
    fn natural() {
        assert_eq!(natural_cmp("jdk-21", "jdk-8"), std::cmp::Ordering::Greater);
    }
}

// ---------------------------------------------------------------------------
// Command line: `machdock --install <dmg|zip|app> [App-Name]`
// ---------------------------------------------------------------------------

/// Installs the (first or named) app of an image without the window. Returns the exit code.
pub fn install_cli(args: &[String]) -> i32 {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: plain Win32 call; output goes to the calling terminal, if any.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let Some(src) = args.first() else {
        eprintln!("Aufruf: machdock --install <Datei.dmg|.zip|.app> [App-Name]");
        return 2;
    };
    let report = |p: Progress| {
        if let Progress::Status(s) = p {
            println!("{s}");
        }
    };
    let img = match crate::dmg::open(Path::new(src), &report) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("Öffnen fehlgeschlagen: {e:#}");
            return 1;
        }
    };
    let app = match args.get(1) {
        Some(n) => img.apps.iter().find(|a| a.name.eq_ignore_ascii_case(n)),
        None => img.apps.first(),
    };
    let Some(app) = app else {
        eprintln!("Keine passende App gefunden.");
        return 1;
    };
    match install(app, &report) {
        Ok(i) => {
            println!("Installiert: {} ({}) in {}", i.name, i.kind, i.install_dir.display());
            if let Some(l) = &i.shortcut {
                println!("Verknüpfung: {}", l.display());
            }
            0
        }
        Err(e) => {
            eprintln!("Installation fehlgeschlagen: {e:#}");
            1
        }
    }
}
