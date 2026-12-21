//! Apps with a Mac UI shell around a portable core (Python / Node.js): installing the core
//! for Windows, a German description of what runs and what doesn't, and the generic Machdock
//! window that runs the core (`machdock.exe --core-app <dir>`).

use crate::model::{AppInfo, AppKind, CoreLang, Progress, RuntimeScan};
use crate::pybrain;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Written into the install dir: how to start the core (read by the core window).
pub const CORE_INFO: &str = "core.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreLaunch {
    pub app_name: String,
    /// "Python" / "Node.js".
    pub runtime: String,
    pub runtime_version: String,
    /// python.exe / node.exe relative to the install dir.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Where the entry point came from (German).
    pub entry_source: String,
    /// Things that do not run on Windows (German, one per line).
    pub missing: Vec<String>,
    pub notes: Vec<String>,
}

pub fn read_launch(dir: &Path) -> Result<CoreLaunch> {
    let text = fs::read_to_string(dir.join(CORE_INFO)).with_context(|| crate::tf!("{} fehlt – ist das eine Machdock-Installation?", dir.join(CORE_INFO).display()))?;
    serde_json::from_str(&text).context(crate::i18n::tr("core.json ist beschädigt"))
}

fn write_launch(dir: &Path, l: &CoreLaunch) -> Result<()> {
    fs::write(dir.join(CORE_INFO), serde_json::to_string_pretty(l)?).context(crate::i18n::tr("core.json konnte nicht geschrieben werden"))
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// Installs the app's core into `staging` (the future `final_dir`).
pub fn install(app: &AppInfo, staging: &Path, _final_dir: &Path, cache: &Path, progress: &dyn Fn(Progress)) -> Result<()> {
    let lang = match app.kind {
        AppKind::CoreApp { lang } => lang,
        _ => bail!("{}", crate::tf!("„{}“ hat keinen erkannten Programmkern.", app.name)),
    };
    let rt = &app.runtimes;
    let mut missing = mac_only_parts(rt, has_own_window(app));
    let launch = match lang {
        CoreLang::Python => {
            let core = rt.python.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Kein Python-Kern gefunden.")))?;
            let entry = core.entry.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Der Startpunkt des Python-Kerns ist unbekannt.")))?;
            let (package, version) = core
                .dists
                .iter()
                .find(|d| Some(pybrain::normalize_name(&d.name)) == core.app_dist)
                .map(|d| (d.name.clone(), d.version.clone()))
                .unwrap_or_else(|| (app.name.clone(), app.version.clone().unwrap_or_default()));
            let module = (entry.args.first().map(String::as_str) == Some("-m")).then(|| entry.args[1].clone());
            let probe = module.as_ref().map(|m| format!("import importlib.util, sys; sys.exit(0 if importlib.util.find_spec({:?}) else 1)", m.split('.').next().unwrap_or(m)));
            // Apps with their own Tk/Qt/… windows start without Machdock's log window, so a
            // broken install has to show up here and not as a silent crash later.
            let gui = core.gui.is_some();
            let probe = match (&module, core.gui.as_deref()) {
                (Some(m), Some("Tk")) => Some(format!("import tkinter; tkinter.Tcl(); import {}", m.split('.').next().unwrap_or(m))),
                _ => probe,
            };
            let opts = pybrain::CoreOptions { package, package_version: version, probe, strict: gui, full_python: gui };
            let info = pybrain::install_core(&app.name, core, &opts, staging, cache, progress)?;
            let mut args = entry.args.clone();
            if let Some(script) = &entry.script {
                // Script entry: copy it (and its sibling modules) into app\.
                let app_dir = staging.join("app");
                fs::create_dir_all(&app_dir)?;
                if let Some(dir) = script.parent() {
                    for e in fs::read_dir(dir)?.flatten() {
                        if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("py")) {
                            fs::copy(e.path(), app_dir.join(e.file_name()))?;
                        }
                    }
                }
                let file = script.file_name().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Ungültiger Skriptpfad")))?;
                args.insert(0, PathBuf::from("app").join(file).to_string_lossy().into_owned());
            }
            missing.extend(info.skipped.iter().map(|s| crate::tf!("macOS-Paket {}", s)));
            missing.extend(info.unavailable.iter().map(|s| crate::tf!("{} (nicht verfügbar unter Windows)", s)));
            CoreLaunch {
                app_name: app.name.clone(),
                runtime: "Python".into(),
                runtime_version: info.python_version.clone(),
                program: if gui { info.python.with_file_name("pythonw.exe") } else { info.python.clone() },
                args,
                entry_source: entry.source.clone(),
                missing,
                notes: info.notes.clone(),
            }
        }
        CoreLang::Node => {
            let core = rt.node.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Kein Node.js-Kern gefunden.")))?;
            let entry = core.entry.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Der Startpunkt des Node.js-Kerns ist unbekannt.")))?;
            let app_src = core.app_dir.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Der App-Ordner (package.json) fehlt.")))?;
            let script = entry.script.as_ref().ok_or_else(|| anyhow!("{}", crate::i18n::tr("Das Startskript fehlt.")))?;
            let (ver, notes) = install_node(core.node_version.as_deref(), staging, cache, progress)?;
            progress(Progress::Status(crate::i18n::tr("App-Dateien werden kopiert …").into()));
            progress(Progress::Fraction(0.9));
            copy_js_tree(app_src, &staging.join("app"))?;
            for a in &core.native_addons {
                missing.push(crate::tf!("natives Modul {}", a.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
            }
            let rel = script.strip_prefix(app_src).context(crate::i18n::tr("Startskript liegt außerhalb des App-Ordners"))?;
            let mut args = vec![PathBuf::from("app").join(rel).to_string_lossy().replace('/', "\\")];
            args.extend(entry.args.iter().cloned());
            CoreLaunch {
                app_name: app.name.clone(),
                runtime: "Node.js".into(),
                runtime_version: ver,
                program: PathBuf::from("node").join("node.exe"),
                args,
                entry_source: entry.source.clone(),
                missing,
                notes,
            }
        }
    };
    write_launch(staging, &launch)
}

/// Whether the app draws its own windows on Windows (no Machdock core window needed).
pub fn has_own_window(app: &AppInfo) -> bool {
    matches!(app.kind, AppKind::CoreApp { lang: CoreLang::Python }) && app.runtimes.python.as_ref().is_some_and(|p| p.gui.is_some())
}

/// Start target and argument string for an app that draws its own windows.
pub fn direct_launch(staging: &Path, final_dir: &Path) -> Result<(PathBuf, String)> {
    let l = read_launch(staging)?;
    Ok((final_dir.join(&l.program), window::join_args(&l.args)))
}

/// Downloads node.exe (official build from nodejs.org, checked against SHASUMS256.txt).
/// Returns (version, notes).
fn install_node(bundled: Option<&str>, staging: &Path, cache: &Path, progress: &dyn Fn(Progress)) -> Result<(String, Vec<String>)> {
    let mut notes = Vec::new();
    progress(Progress::Status(crate::i18n::tr("Node.js für Windows wird gesucht …").into()));
    let ver = match bundled.filter(|v| v.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))) {
        Some(v) => v.to_string(),
        None => {
            let idx = pybrain::get_json("https://nodejs.org/dist/index.json")?;
            let v = idx
                .as_array()
                .into_iter()
                .flatten()
                .find(|e| e["lts"].is_string() && e["files"].as_array().is_some_and(|f| f.iter().any(|x| x == "win-x64-exe")))
                .and_then(|e| e["version"].as_str())
                .map(|v| v.trim_start_matches('v').to_string())
                .ok_or_else(|| anyhow!("{}", crate::i18n::tr("nodejs.org nennt keine aktuelle LTS-Version.")))?;
            notes.push(crate::tf!("Node.js {} (LTS) – die Version im Mac-Bundle war unbekannt", v));
            v
        }
    };
    let sums = pybrain::get_text(&format!("https://nodejs.org/dist/v{ver}/SHASUMS256.txt"))?;
    let sha = sums
        .lines()
        .find_map(|l| {
            let mut it = l.split_whitespace();
            let h = it.next()?;
            (it.next()? == "win-x64/node.exe").then(|| h.to_ascii_lowercase())
        })
        .ok_or_else(|| anyhow!("{}", crate::tf!("Keine Prüfsumme für node.exe {} gefunden.", ver)))?;
    let dest = cache.join(format!("node-v{ver}-win-x64.exe"));
    progress(Progress::Status(crate::tf!("Node.js {} wird heruntergeladen …", ver)));
    pybrain::fetch_verified(&format!("https://nodejs.org/dist/v{ver}/win-x64/node.exe"), &sha, &dest, &|d, t| {
        if let Some(t) = t.filter(|t| *t > 0) {
            progress(Progress::Fraction(0.05 + 0.8 * d as f32 / t as f32));
        }
    })?;
    let dir = staging.join("node");
    fs::create_dir_all(&dir)?;
    fs::copy(&dest, dir.join("node.exe")).context(crate::i18n::tr("node.exe konnte nicht kopiert werden"))?;
    Ok((ver, notes))
}

/// Copies a JS app folder, leaving out native addons and macOS binaries.
fn copy_js_tree(src: &Path, dst: &Path) -> Result<()> {
    for e in walkdir::WalkDir::new(src).follow_links(false).into_iter().filter_entry(|e| e.file_name() != ".git") {
        let e = e?;
        let rel = e.path().strip_prefix(src)?;
        let target = dst.join(rel);
        if e.file_type().is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if !e.file_type().is_file() {
            continue;
        }
        let lower = e.file_name().to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".node") || lower.ends_with(".dylib") || lower.ends_with(".so") {
            continue;
        }
        if let Some(p) = target.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(e.path(), &target).with_context(|| crate::tf!("Kopieren fehlgeschlagen: {}", e.path().display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Description (German)
// ---------------------------------------------------------------------------

/// Parts of the bundle that stay macOS-only.
fn mac_only_parts(rt: &RuntimeScan, own_window: bool) -> Vec<String> {
    let mut out = Vec::new();
    if !rt.shell.is_empty() && !own_window {
        out.push(crate::tf!("Mac-Oberfläche ({}) – ersetzt durch das Machdock-Fenster", rt.shell.join(", ")));
    }
    for h in &rt.helpers {
        out.push(crate::tf!("Hilfsprogramm {} ({}, Mac-Programm)", h.rel_path.rsplit('/').next().unwrap_or(&h.rel_path), h.lang));
    }
    out
}

/// What Machdock found, what will run on Windows and what won't (German).
pub struct Description {
    pub found: Vec<String>,
    pub runs: Vec<String>,
    pub not_runs: Vec<String>,
}

pub fn describe(app: &AppInfo) -> Description {
    let rt = &app.runtimes;
    let mut found = Vec::new();
    let mut runs = Vec::new();
    let mut not_runs = Vec::new();
    if !rt.shell.is_empty() {
        let main = if rt.shell.iter().any(|s| s == "Swift" || s == "SwiftUI") { crate::i18n::tr("Swift-Oberfläche") } else { crate::i18n::tr("Mac-Oberfläche") };
        found.push(format!("{main} ({})", rt.shell.join(", ")));
    }
    if let Some(p) = &rt.python {
        let ver = p.version.as_deref().map(|v| format!(" {v}")).unwrap_or_default();
        let mut s = crate::tf!("Python-Kern{} ({}", ver, p.packager);
        if !p.dists.is_empty() {
            s.push_str(&crate::tf!(", {} Pakete", p.dists.len()));
        }
        s.push(')');
        found.push(s);
        if p.compiled_only {
            not_runs.push(crate::tf!("Python-Code ist im Mac-Programm kompiliert ({}) und lässt sich nicht übernehmen", p.packager));
        } else if let Some(e) = &p.entry {
            let what = if let Some(sc) = &e.script { sc.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { e.args.join(" ") };
            runs.push(crate::tf!("Python-Kern mit Python von python.org: python {} (Startpunkt aus {})", what, e.source));
            let (darwin, _) = pybrain::platform_split(&p.dists, p.minor().as_deref());
            let mac: Vec<&str> = p
                .dists
                .iter()
                .filter(|d| {
                    let n = pybrain::normalize_name(&d.name);
                    n.starts_with("pyobjc") || darwin.contains(&n)
                })
                .map(|d| d.name.as_str())
                .collect();
            let native = p.dists.iter().filter(|d| d.native && !mac.contains(&d.name.as_str())).count();
            if native > 0 {
                runs.push(crate::tf!("Pakete mit Mac-Binärcode ({}): als Windows-Version von PyPI, falls vorhanden", native));
            }
            if !mac.is_empty() {
                not_runs.push(crate::tf!("macOS-Pakete: {}", short_list(&mac, 6)));
            }
        } else {
            not_runs.push(crate::i18n::tr("Python-Laufzeit ohne erkennbaren Startpunkt (vermutlich nur für Erweiterungen)").into());
        }
    }
    if let Some(n) = &rt.node {
        let ver = n.node_version.as_deref().map(|v| format!(" {v}")).unwrap_or_default();
        found.push(format!("Node.js-Kern{ver}{}", n.name.as_deref().map(|x| format!(" ({x})")).unwrap_or_default()));
        if let Some(e) = &n.entry {
            runs.push(crate::tf!("Node.js-Kern mit node.exe von nodejs.org (Startpunkt aus {})", e.source));
        }
        if !n.native_addons.is_empty() {
            not_runs.push(crate::tf!("{} native Node-Module (macOS-Binärcode)", n.native_addons.len()));
        }
    }
    if let Some(d) = &rt.dotnet {
        found.push(crate::tf!(".NET-App{}{}", d.ui.as_deref().map(|u| crate::tf!(" mit {}", u)).unwrap_or_default(), d.framework.as_deref().map(|f| format!(" ({f})")).unwrap_or_default()));
        not_runs.push(if d.ui.is_some() { crate::i18n::tr(".NET-Oberfläche: meist gibt es eine Windows-Version der App").into() } else { crate::i18n::tr(".NET-Teil: braucht die Windows-Version der App").into() });
    }
    if rt.java && !matches!(app.kind, AppKind::Java { .. }) {
        found.push(crate::i18n::tr("Java-Bibliotheken (JAR)").into());
    }
    for f in &rt.frameworks {
        found.push(crate::tf!("Framework {}", f));
        not_runs.push(crate::tf!("{}: plattformübergreifend – die App hat meist eine offizielle Windows-Version", f));
    }
    if !rt.helpers.is_empty() {
        let names: Vec<String> = rt.helpers.iter().map(|h| format!("{} ({})", h.rel_path.rsplit('/').next().unwrap_or(&h.rel_path), h.lang)).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        found.push(crate::tf!("Hilfsprogramme: {}", short_list(&refs, 4)));
        not_runs.push(crate::i18n::tr("Hilfsprogramme (Mac-Binärcode)").into());
    }
    if has_own_window(app) {
        let gui = rt.python.as_ref().and_then(|p| p.gui.as_deref()).unwrap_or_default();
        runs.insert(0, crate::tf!("die Original-Oberfläche der App ({})", gui));
    } else if matches!(app.kind, AppKind::CoreApp { .. }) && !rt.shell.is_empty() {
        not_runs.insert(0, crate::tf!("die Mac-Oberfläche ({}) – stattdessen zeigt Machdock ein eigenes Fenster mit Ausgabe und Bedienknöpfen", rt.shell.join(", ")));
    }
    Description { found, runs, not_runs }
}

fn short_list(items: &[&str], max: usize) -> String {
    let mut s = items.iter().take(max).copied().collect::<Vec<_>>().join(", ");
    if items.len() > max {
        s.push_str(&crate::tf!(" und {} weitere", items.len() - max));
    }
    s
}

// ---------------------------------------------------------------------------
// Local web server detection
// ---------------------------------------------------------------------------

/// A local http URL announced in a log line ("Uvicorn running on http://127.0.0.1:8000",
/// "Listening on port 3000", "http://localhost:5173/").
pub fn detect_url(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for host in ["http://127.0.0.1:", "http://localhost:", "http://0.0.0.0:", "http://[::1]:", "https://127.0.0.1:", "https://localhost:"] {
        if let Some(i) = lower.find(host) {
            let rest = &line[i + host.len()..];
            let port: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if port.is_empty() {
                continue;
            }
            let path: String = rest[port.len()..].chars().take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | ')' | '>' | ',')).collect();
            let scheme = if host.starts_with("https") { "https" } else { "http" };
            let path = if path.starts_with('/') { path.trim_end_matches('.').to_string() } else { "/".into() };
            return Some(format!("{scheme}://127.0.0.1:{port}{path}"));
        }
    }
    let listening = lower.contains("listening on") || lower.contains("listening at") || lower.contains("server started on") || lower.contains("running on");
    if listening && let Some(i) = lower.rfind("port") {
        let port: String = lower[i + 4..].trim_start_matches([' ', ':', '=']).chars().take_while(|c| c.is_ascii_digit()).collect();
        if (2..=5).contains(&port.len()) {
            return Some(format!("http://127.0.0.1:{port}/"));
        }
    }
    if listening && let Some(i) = lower.rfind(':') {
        let port: String = lower[i + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if (2..=5).contains(&port.len()) && lower[i + 1 + port.len()..].trim().is_empty() {
            return Some(format!("http://127.0.0.1:{port}/"));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Window (`--core-app <dir>`)
// ---------------------------------------------------------------------------

pub use window::run;

mod window {
    use super::{CoreLaunch, detect_url, read_launch, write_launch};
    use std::path::PathBuf;
    use rust_glass::context::HostCommand;
    use rust_glass::prelude::*;
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{Receiver, Sender, channel};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const MAX_LINES: usize = 5000;
    const ROW_H: f32 = 17.0;

    enum Ev {
        Line(String, bool),
        Exited(Option<i32>),
    }

    struct CoreWindow {
        dir: PathBuf,
        launch: CoreLaunch,
        args_text: String,
        child: Option<Child>,
        run_id: u64,
        tx: Sender<(u64, Ev)>,
        rx: Receiver<(u64, Ev)>,
        waker: Option<rust_glass::context::Waker>,
        lines: Vec<(String, bool)>,
        url: Option<String>,
        status: String,
        running: bool,
        follow: bool,
        icon: Option<ImageId>,
        icon_loaded: bool,
        wallpaper: Option<(ImageId, bool)>,
    }

    /// Opens the window for the core installed in `dir` and starts it.
    pub fn run(dir: PathBuf) -> Result<(), String> {
        let launch = read_launch(&dir).map_err(|e| format!("{e:#}"))?;
        let (tx, rx) = channel();
        let app = CoreWindow {
            args_text: join_args(&launch.args),
            dir,
            launch,
            child: None,
            run_id: 0,
            tx,
            rx,
            waker: None,
            lines: Vec::new(),
            url: None,
            status: String::new(),
            running: false,
            follow: true,
            icon: None,
            icon_loaded: false,
            wallpaper: None,
        };
        let options = Options {
            title: app.launch.app_name.clone(),
            size: (900.0, 620.0),
            min_size: (640.0, 460.0),
            title_bar_follows_theme: true,
            ..Default::default()
        };
        rust_glass::run(options, app)
    }

    pub(super) fn join_args(args: &[String]) -> String {
        args.iter().map(|a| if a.is_empty() || a.contains([' ', '"']) { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.clone() }).collect::<Vec<_>>().join(" ")
    }

    /// Splits an argument line (double quotes group words).
    fn split_args(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut quoted = false;
        let mut any = false;
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if chars.peek() == Some(&'"') => {
                    cur.push('"');
                    chars.next();
                }
                '"' => {
                    quoted = !quoted;
                    any = true;
                }
                ' ' | '\t' if !quoted => {
                    if !cur.is_empty() || any {
                        out.push(std::mem::take(&mut cur));
                    }
                    any = false;
                }
                c => cur.push(c),
            }
        }
        if !cur.is_empty() || any {
            out.push(cur);
        }
        out
    }

    impl CoreWindow {
        fn start(&mut self) {
            self.stop();
            self.run_id += 1;
            let run_id = self.run_id;
            let program = self.dir.join(&self.launch.program);
            self.url = None;
            self.lines.push((format!("▶ {} {}", self.launch.program.display(), join_args(&self.launch.args)), true));
            let mut cmd = Command::new(&program);
            cmd.args(&self.launch.args)
                .current_dir(&self.dir)
                .env("PYTHONIOENCODING", "utf-8")
                .env("PYTHONUNBUFFERED", "1")
                .env("FORCE_COLOR", "0")
                .env("NO_COLOR", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW);
            match cmd.spawn() {
                Ok(mut child) => {
                    crate::brainclient::adopt(&child);
                    for (stream, is_err) in [(child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), false), (child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>), true)] {
                        let Some(stream) = stream else { continue };
                        let tx = self.tx.clone();
                        let waker = self.waker.clone();
                        std::thread::spawn(move || {
                            let mut r = BufReader::new(stream);
                            let mut buf = Vec::new();
                            while r.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                                let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                                buf.clear();
                                if tx.send((run_id, Ev::Line(strip_ansi(&line), is_err))).is_err() {
                                    break;
                                }
                                if let Some(w) = &waker {
                                    w.wake();
                                }
                            }
                        });
                    }
                    self.child = Some(child);
                    self.running = true;
                    self.status = crate::i18n::tr("Läuft").into();
                }
                Err(e) => {
                    self.running = false;
                    self.status = crate::i18n::tr("Start fehlgeschlagen").into();
                    self.lines.push((crate::tf!("Konnte {} nicht starten: {}", program.display(), e), true));
                }
            }
        }

        fn stop(&mut self) {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
                self.lines.push((crate::i18n::tr("■ Beendet.").into(), true));
            }
            self.running = false;
        }

        fn poll(&mut self, ctx: &mut Context) {
            while let Ok((run_id, ev)) = self.rx.try_recv() {
                if run_id != self.run_id {
                    continue;
                }
                match ev {
                    Ev::Line(l, err) => {
                        if self.url.is_none()
                            && let Some(u) = detect_url(&l)
                        {
                            self.url = Some(u);
                        }
                        self.lines.push((l, err));
                    }
                    Ev::Exited(code) => {
                        self.running = false;
                        self.status = match code {
                            Some(0) => crate::i18n::tr("Beendet").into(),
                            Some(c) => crate::tf!("Beendet (Code {})", c),
                            None => crate::i18n::tr("Beendet").into(),
                        };
                    }
                }
                ctx.request_repaint();
            }
            if self.lines.len() > MAX_LINES {
                let cut = self.lines.len() - MAX_LINES;
                self.lines.drain(..cut);
            }
            // Process exit (checked here: the readers only see EOF).
            if let Some(c) = &mut self.child
                && let Ok(Some(st)) = c.try_wait()
            {
                self.child = None;
                let _ = self.tx.send((self.run_id, Ev::Exited(st.code())));
                ctx.request_repaint();
            }
            if self.running {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }

        fn apply_args(&mut self) {
            self.launch.args = split_args(&self.args_text);
            let _ = write_launch(&self.dir, &self.launch);
            self.start();
        }
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut it = s.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\u{1b}' {
                if it.peek() == Some(&'[') {
                    it.next();
                    for d in it.by_ref() {
                        if d.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
                continue;
            }
            out.push(c);
        }
        out
    }

    impl App for CoreWindow {
        fn setup(&mut self, ctx: &mut Context) {
            self.waker = ctx.waker();
            ctx.theme.accent = Color::BLUE;
            self.start();
        }

        fn window_created(&mut self, window: &winit::window::Window) {
            crate::chrome::install(window);
        }

        fn update(&mut self, ctx: &mut Context, _info: &FrameInfo) {
            ctx.theme.dark = crate::ui::system_dark();
            self.poll(ctx);
            if !self.icon_loaded {
                self.icon_loaded = true;
                if let Ok(img) = image::open(self.dir.join("icon.ico")) {
                    let img = img.to_rgba8();
                    self.icon = Some(ctx.add_image(img.width(), img.height(), img.into_raw()));
                }
            }
            let dark = ctx.theme.dark;
            if self.wallpaper.map(|(_, d)| d) != Some(dark) {
                if let Some((old, _)) = self.wallpaper.take() {
                    ctx.remove_image(old);
                }
                let id = ctx.add_image(960, 640, crate::ui::render_wallpaper(960, 640, dark));
                self.wallpaper = Some((id, dark));
            }
            if let Some((img, _)) = self.wallpaper {
                let screen = ctx.screen.expand(64.0);
                ctx.background().image(screen, 0.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
            }

            let screen = ctx.screen;
            let page = Rect { min: vec2(14.0, 46.0), max: vec2(screen.max.x - 14.0, screen.max.y - 14.0) };
            let n_lines = self.lines.len();
            region(ctx, "core", page, |ui| {
                ui.card(|ui| {
                    ui.horizontal(|ui| {
                        match self.icon {
                            Some(id) => {
                                ui.image(id, vec2(52.0, 52.0), 12.0);
                            }
                            None => {
                                let r = ui.allocate(vec2(52.0, 52.0));
                                let fill = ui.surface.strong_fill_color();
                                let fg = ui.surface.secondary_color();
                                let mut p = ui.painter();
                                p.fill(r, Corner::Radius(12.0), fill);
                                p.icon(r.center(), 24.0, Icon::Window, fg);
                            }
                        }
                        ui.vertical(420.0, |ui| {
                            let tc = ui.surface.text_color();
                            ui.styled_text(&self.launch.app_name, TextStyle::new(22.0).weight(Weight::Bold), tc);
                            ui.caption(&crate::tf!("{} {} · Startpunkt: {}", self.launch.runtime, self.launch.runtime_version, self.launch.entry_source));
                            let (txt, col) = if self.running { (self.status.as_str(), Color::GREEN) } else { (self.status.as_str(), Color::ORANGE) };
                            badge(ui, txt, col);
                        });
                    });
                    ui.horizontal(|ui| {
                        if self.running {
                            if ui.add(Button::new(crate::i18n::tr("Stoppen")).icon(Icon::Pause)).clicked() {
                                self.stop();
                                self.status = crate::i18n::tr("Gestoppt").into();
                            }
                        } else if ui.add(Button::new(crate::i18n::tr("Starten")).icon(Icon::Play).prominent()).clicked() {
                            self.start();
                        }
                        if let Some(u) = self.url.clone()
                            && ui.add(Button::new(crate::i18n::tr("Im Fenster öffnen")).icon(Icon::Window).prominent()).clicked()
                        {
                            ui.ctx.host_commands.push(HostCommand::OpenUrl(u));
                        }
                        if ui.add(Button::new(crate::i18n::tr("Ordner")).icon(Icon::Folder)).clicked() {
                            let _ = Command::new("explorer").arg(&self.dir).spawn();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.secondary(crate::i18n::tr("Argumente:"));
                        ui.add(TextEdit::new(&mut self.args_text).width((page.width() - 380.0).clamp(160.0, 900.0)));
                        if ui.add(Button::new(crate::i18n::tr("Übernehmen und neu starten")).icon(Icon::Check)).clicked() {
                            self.apply_args();
                        }
                    });
                    if let Some(u) = &self.url {
                        ui.caption(&crate::tf!("Die App bietet eine Oberfläche im Browser an: {}", u));
                    }
                    if !self.launch.missing.is_empty() {
                        ui.caption(&crate::tf!("Läuft nicht unter Windows: {}", self.launch.missing.join(" · ")));
                    }
                });
                ui.space(6.0);
                let h = ui.available_height();
                if self.follow {
                    let stride = ROW_H + ui.spacing;
                    rust_glass::widgets::scroll::set_scroll_offset(ui, "log", vec2(0.0, (n_lines as f32 * stride - h + 24.0).max(0.0)));
                }
                ui.card(|ui| {
                    let lines = &self.lines;
                    ScrollArea::both().id("log").height((h - 28.0).max(80.0)).content_width(1600.0).show_rows(ui, ROW_H, lines.len(), |ui, rows| {
                        for i in rows {
                            let (l, err) = &lines[i];
                            let col = if *err { ui.surface.secondary_color() } else { ui.surface.text_color() };
                            let text: String = l.chars().take(400).collect();
                            ui.styled_text(if text.is_empty() { " " } else { &text }, TextStyle::new(12.0).mono(), col);
                        }
                    });
                });
            });
            crate::ui::traffic_lights(ctx, 18.0, 16.0);
        }
    }

    impl Drop for CoreWindow {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn badge(ui: &mut Ui, text: &str, color: Color) {
        let layout = ui.layout_text(text, &TextStyle::new(12.0).weight(Weight::Semibold));
        let r = ui.allocate(layout.size + vec2(18.0, 8.0));
        let mut p = ui.painter();
        p.fill(r, Corner::Capsule, color.alpha(0.18));
        p.text_centered(r, &layout, color, 1.0);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn args_roundtrip() {
            let a = vec!["-m".to_string(), "demo".into(), "a b".into(), "".into()];
            assert_eq!(split_args(&join_args(&a)), a);
            assert_eq!(strip_ansi("\u{1b}[32mOK\u{1b}[0m"), "OK");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_in_logs() {
        assert_eq!(detect_url("INFO:     Uvicorn running on http://127.0.0.1:8000 (Press CTRL+C to quit)").as_deref(), Some("http://127.0.0.1:8000/"));
        assert_eq!(detect_url("  ➜  Local:   http://localhost:5173/app/").as_deref(), Some("http://127.0.0.1:5173/app/"));
        assert_eq!(detect_url("Server listening on port 3000").as_deref(), Some("http://127.0.0.1:3000/"));
        assert_eq!(detect_url("Listening on 0.0.0.0:8080").as_deref(), Some("http://127.0.0.1:8080/"));
        assert_eq!(detect_url("Running on http://0.0.0.0:7860").as_deref(), Some("http://127.0.0.1:7860/"));
        assert_eq!(detect_url("fetching https://example.com:443/x"), None);
        assert_eq!(detect_url("loaded 3000 items"), None);
    }
}
