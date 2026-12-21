//! Shared data types between the analysis backend, the installers and the UI.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// CPU architectures found in a Mach-O executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arch {
    X86_64,
    Arm64,
    I386,
    PowerPc,
    Other(u32),
}

impl Arch {
    pub fn label(&self) -> String {
        match self {
            Arch::X86_64 => "Intel (x86_64)".into(),
            Arch::Arm64 => "Apple Silicon (arm64)".into(),
            Arch::I386 => "Intel 32-bit".into(),
            Arch::PowerPc => "PowerPC".into(),
            Arch::Other(c) => format!("CPU 0x{c:x}"),
        }
    }
}

/// What kind of app the bundle is, which decides if/how it can run on Windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppKind {
    /// Electron app: app.asar can be repackaged with the Windows Electron runtime.
    Electron {
        /// Electron version (e.g. "28.2.1") if it could be determined.
        version: Option<String>,
        /// Path to Contents/Resources/app.asar or Contents/Resources/app (dir).
        app_payload: PathBuf,
        /// true if app.asar.unpacked contains native .node modules (macOS-only binaries).
        has_native_modules: bool,
    },
    /// Java app: jars can run on a Windows JRE.
    Java {
        /// Directory holding the jars.
        jar_dir: PathBuf,
        /// Main jar (if a runnable jar was found) .
        main_jar: Option<PathBuf>,
        /// Main class from Info.plist (JVMMainClassName / MainClass), if any.
        main_class: Option<String>,
        /// Extra JVM options from Info.plist, if any.
        jvm_options: Vec<String>,
    },
    /// Wine/Wineskin/CrossOver wrapper that contains a real Windows .exe.
    WineWrapped {
        /// Candidate Windows executables, best guess first.
        exes: Vec<PathBuf>,
    },
    /// Unity game (needs the Windows build of the game).
    Unity,
    /// Python app bundled with py2app.
    Python,
    /// Mac shell around a pure-Python "brain" (Contents/Resources/brain/manifest.json):
    /// the brain runs on Windows with python.org CPython + PyPI wheels, Machdock draws the window.
    PyBrain {
        /// Contents/Resources/brain.
        brain_dir: PathBuf,
        /// Import name of the app's Python package (e.g. "freefall").
        package: String,
    },
    /// Mac shell (Swift/AppKit/...) around a portable core (Python or Node.js) with a known
    /// entry point: the core runs on Windows, Machdock shows a generic window (`--core-app`).
    /// Details are in `AppInfo::runtimes`.
    CoreApp { lang: CoreLang },
    /// Native macOS binary (Cocoa/SwiftUI/Qt/...). Cannot run on Windows.
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoreLang {
    Python,
    Node,
}

impl CoreLang {
    pub fn label(&self) -> &'static str {
        match self {
            CoreLang::Python => "Python",
            CoreLang::Node => "Node.js",
        }
    }
}

impl AppKind {
    pub fn label(&self) -> &'static str {
        match self {
            AppKind::Electron { .. } => "Electron",
            AppKind::Java { .. } => "Java",
            AppKind::WineWrapped { .. } => crate::i18n::tr("Wine-Paket (enthält Windows-EXE)"),
            AppKind::Unity => crate::i18n::tr("Unity-Spiel"),
            AppKind::Python => "Python (py2app)",
            AppKind::PyBrain { .. } => crate::i18n::tr("Python-Agent mit Mac-Oberfläche"),
            AppKind::CoreApp { lang: CoreLang::Python } => crate::i18n::tr("Mac-Oberfläche mit Python-Kern"),
            AppKind::CoreApp { lang: CoreLang::Node } => crate::i18n::tr("Mac-Oberfläche mit Node.js-Kern"),
            AppKind::Native => crate::i18n::tr("Native macOS-App"),
        }
    }

    /// Whether Machdock can install it to run on Windows.
    pub fn support(&self) -> Support {
        match self {
            AppKind::Electron { has_native_modules: false, .. } => Support::Installable,
            AppKind::Electron { has_native_modules: true, .. } => Support::Experimental,
            AppKind::Java { .. } => Support::Installable,
            AppKind::PyBrain { .. } => Support::Installable,
            // the core runs; the Mac UI is replaced by Machdock's generic window
            AppKind::CoreApp { .. } => Support::Experimental,
            AppKind::WineWrapped { exes } if !exes.is_empty() => Support::Installable,
            AppKind::WineWrapped { .. } => Support::Unsupported,
            // native code: installable, started through the Machdock runtime (experimental)
            AppKind::Unity | AppKind::Python | AppKind::Native => Support::Runtime,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Installable,
    Experimental,
    /// Mac binary kept as-is and started via the Machdock runtime (`machdock --run`).
    Runtime,
    Unsupported,
}

/// Result of analysing one .app bundle.
#[derive(Debug, Clone)]
#[allow(dead_code)] // executable/icon_path are kept for diagnostics.
pub struct AppInfo {
    /// Path to the extracted `Foo.app` directory.
    pub bundle_path: PathBuf,
    /// CFBundleDisplayName / CFBundleName / folder name.
    pub name: String,
    pub bundle_id: Option<String>,
    /// CFBundleShortVersionString (fallback CFBundleVersion).
    pub version: Option<String>,
    /// LSMinimumSystemVersion.
    pub min_macos: Option<String>,
    pub copyright: Option<String>,
    /// Path to the main executable (Contents/MacOS/<CFBundleExecutable>).
    pub executable: Option<PathBuf>,
    pub archs: Vec<Arch>,
    pub kind: AppKind,
    /// Path to the .icns file, if any.
    pub icon_path: Option<PathBuf>,
    /// Decoded icon (largest available), RGBA8.
    pub icon: Option<IconImage>,
    /// Info.plist rendered as pretty XML text for display.
    pub info_plist_text: String,
    /// Total size of the bundle in bytes.
    pub size_bytes: u64,
    /// Embedded runtimes, frameworks and helper programs found in the bundle.
    pub runtimes: RuntimeScan,
}

// ---------------------------------------------------------------------------
// Embedded runtimes (bundle::scan_runtimes)
// ---------------------------------------------------------------------------

/// Everything Machdock found inside `Contents/` besides the main executable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeScan {
    /// Technologies of the main executable's UI, e.g. "SwiftUI", "AppKit", "Swift".
    pub shell: Vec<String>,
    pub python: Option<PythonCore>,
    pub node: Option<NodeCore>,
    pub dotnet: Option<DotnetCore>,
    /// Jars found (the Java kind itself is detected separately).
    pub java: bool,
    /// Cross-platform UI frameworks (Qt, Flutter, Tauri, wxWidgets, …).
    pub frameworks: Vec<String>,
    /// Extra Mach-O programs (CLIs, helpers), not the main executable.
    pub helpers: Vec<Helper>,
    /// Links found in Info.plist / resources (used for the open-source lookup).
    pub urls: Vec<String>,
}

impl RuntimeScan {
    /// Whether anything worth explaining was found.
    pub fn is_empty(&self) -> bool {
        self.python.is_none() && self.node.is_none() && self.dotnet.is_none() && !self.java && self.frameworks.is_empty() && self.helpers.is_empty()
    }
}

/// A Python installation/app code embedded in the bundle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PythonCore {
    /// How it was packaged: "Python-Laufzeit", "PyInstaller", "py2app", "Briefcase", "Manifest".
    pub packager: String,
    /// CPython version ("3.13" or "3.13.18"), if known.
    pub version: Option<String>,
    /// Folders that hold importable packages (site-packages, app_packages, app, …).
    pub site_dirs: Vec<PathBuf>,
    /// Installed distributions found via *.dist-info / *.egg-info.
    pub dists: Vec<PyDist>,
    /// Pins from manifests / requirements files (name, version) without a dist-info.
    pub pins: Vec<(String, String)>,
    /// Top-level packages/modules that belong to no distribution (the app's own code).
    pub orphans: Vec<PathBuf>,
    /// The app's own distribution (normalised name), if one matches the app.
    pub app_dist: Option<String>,
    pub entry: Option<Entry>,
    /// The code only exists compiled inside the Mac executable (PyInstaller).
    pub compiled_only: bool,
    /// Cross-platform GUI toolkit the app's own code draws its windows with ("Tk", "Qt", …).
    /// Such apps keep their original windows on Windows.
    pub gui: Option<String>,
}

impl PythonCore {
    pub fn minor(&self) -> Option<String> {
        let v = self.version.as_deref()?;
        let parts: Vec<&str> = v.split('.').take(2).collect();
        (parts.len() == 2).then(|| parts.join("."))
    }
}

/// One installed Python distribution inside the bundle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PyDist {
    pub name: String,
    pub version: String,
    /// The *.dist-info / *.egg-info folder.
    pub meta_dir: PathBuf,
    /// Only `-any` wheel tags (or no native files): can be copied from the bundle.
    pub pure: bool,
    /// Ships native macOS libraries (.so/.dylib).
    pub native: bool,
    /// Top-level import names / files it owns.
    pub top_level: Vec<String>,
    /// console_scripts: (command, "module:function").
    pub console_scripts: Vec<(String, String)>,
    /// Raw Requires-Dist values.
    pub requires: Vec<String>,
}

/// How to start a core. `args` follow the program (python.exe / node.exe).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Python: ["-m", "pkg", "serve"]; script / Node: the script path inside the bundle + args.
    pub args: Vec<String>,
    /// Script file inside the bundle (Python script or Node main), if the entry is a file.
    pub script: Option<PathBuf>,
    /// Where the entry point came from (German, shown to the user).
    pub source: String,
}

/// A Node.js app (non-Electron) embedded in the bundle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeCore {
    /// Bundled Mach-O `node` binary.
    pub node_binary: Option<PathBuf>,
    /// Node version of the bundled binary, if found.
    pub node_version: Option<String>,
    /// Folder holding package.json (the app root).
    pub app_dir: Option<PathBuf>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub has_node_modules: bool,
    /// Native addons (*.node) – macOS binaries, cannot load on Windows.
    pub native_addons: Vec<PathBuf>,
    pub entry: Option<Entry>,
}

/// A .NET app (framework-dependent or self-contained).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DotnetCore {
    pub main_dll: Option<PathBuf>,
    /// Target framework from *.runtimeconfig.json, e.g. "Microsoft.NETCore.App 8.0.0".
    pub framework: Option<String>,
    /// UI toolkit: "Avalonia", "MAUI", "Uno" …
    pub ui: Option<String>,
    /// Ships its own macOS runtime (libcoreclr.dylib).
    pub self_contained: bool,
}

/// A Mach-O helper program found in the bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Helper {
    /// Path relative to the bundle.
    pub rel_path: String,
    /// "Go", "Rust", "C/C++", "Swift" …
    pub lang: String,
    pub archs: Vec<Arch>,
}

#[derive(Debug, Clone)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Result of opening a DMG (or zip/pkg/app).
#[derive(Debug, Clone)]
pub struct OpenedImage {
    pub source: PathBuf,
    /// Directory the content was extracted to.
    pub extract_dir: PathBuf,
    /// All .app bundles found (top-level ones, not nested helper apps).
    pub apps: Vec<AppInfo>,
    /// Non-fatal notes for the user (German).
    pub notes: Vec<String>,
}

/// One app installed by Machdock (stored as manifest.json in its install dir).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Stable id (sanitised bundle id or name).
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub kind: String,
    pub install_dir: PathBuf,
    /// Exe or launcher the shortcut points to.
    pub launch_target: PathBuf,
    pub launch_args: String,
    pub shortcut: Option<PathBuf>,
    pub icon_ico: Option<PathBuf>,
    /// RFC3339 install time.
    pub installed_at: String,
}

/// A Windows package found via winget.
#[derive(Debug, Clone)]
pub struct WingetPackage {
    pub name: String,
    pub id: String,
    pub version: String,
}

/// Progress messages from background work to the UI.
#[derive(Debug, Clone)]
pub enum Progress {
    Status(String),
    /// 0.0..=1.0
    Fraction(f32),
}
