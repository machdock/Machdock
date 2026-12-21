//! Machdock macOS runtime: runs x86_64 macOS Mach-O executables natively on Windows x64.
//!
//! macOS on Intel uses the System V AMD64 ABI, so guest code runs directly on the
//! CPU; every libSystem import is bound to an `extern "sysv64"` shim in `shims`.
//! Objective-C programs are supported through `objc` (own objc4-compatible runtime,
//! a Foundation subset and an AppKit subset mapped to Win32 windows and controls).
//! Other frameworks and arm64-only binaries are detected and explained by [`inspect`].
#![allow(unsafe_op_in_unsafe_fn)]
#![allow(dead_code)]

mod arm;
mod images;
mod loader;
mod macho;
mod objc;
mod rt;
#[cfg(debug_assertions)]
mod sampler;
mod shims;
mod swiftrefs;
mod swiftrt;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use macho::{DylibKind, MachO};
use std::path::Path;

pub struct Inspection {
    pub archs: Vec<String>,
    /// The file has code Machdock runs: Intel code, or arm64 code for the emulator.
    pub has_x86_64: bool,
    pub dylibs: Vec<String>,
    pub missing_dylibs: Vec<String>,
    pub missing_symbols: Vec<String>,
    /// Everything the program names is there.
    pub runnable: bool,
    /// Worth a try: parts may be missing, but nothing the start itself needs.
    pub startable: bool,
    pub reason: Option<String>,
}

/// Analyse a macOS executable without running it.
pub fn inspect(binary: &Path) -> Result<Inspection> {
    let data = std::fs::read(binary).with_context(|| format!("{} konnte nicht gelesen werden", binary.display()))?;
    let a = analyze(&data, Some(binary))?;
    let mut reasons: Vec<String> = a.blockers.clone();
    if !a.missing_dylibs.is_empty() {
        reasons.push(missing_dylib_reason(&a.missing_dylibs));
    }
    if !a.missing_symbols.is_empty() {
        let n = a.missing_symbol_total;
        let shown: Vec<&str> = a.missing_symbols.iter().take(8).map(|s| s.as_str()).collect();
        let hard = !reasons.is_empty();
        reasons.push(format!(
            "{n} benötigte Systemfunktion(en) bildet Machdock noch nicht nach ({}{}).{}",
            shown.join(", "),
            if n > shown.len() { ", …" } else { "" },
            if hard { "" } else { " Ein Start ist möglich, bricht aber ab, sobald das Programm eine davon aufruft." }
        ));
    }
    let runnable = reasons.is_empty();
    let startable = a.blockers.is_empty() && a.missing_dylibs.iter().all(|d| is_system_lib(d));
    Ok(Inspection {
        archs: a.archs,
        has_x86_64: a.has_x86_64,
        dylibs: a.dylibs,
        missing_dylibs: a.missing_dylibs,
        missing_symbols: a.missing_symbols,
        runnable,
        startable,
        reason: if runnable { None } else { Some(reasons.join(" ")) },
    })
}

/// Load and run the binary in this process; returns the guest's exit code. argv[0] = binary path.
///
/// Missing libSystem functions do not prevent the start: they are bound to stubs that
/// report the function name and end the program with exit code 134 when called.
pub fn run(binary: &Path, args: &[String]) -> Result<i32> {
    let data = std::fs::read(binary).with_context(|| format!("{} konnte nicht gelesen werden", binary.display()))?;
    let a = analyze(&data, Some(binary))?;
    if let Some(b) = a.blockers.first() {
        anyhow::bail!("{b}");
    }
    // System frameworks without an own version are tried anyway (placeholders, see `objc`).
    if !a.missing_dylibs.iter().all(|d| is_system_lib(d)) {
        anyhow::bail!("{}", missing_dylib_reason(&a.missing_dylibs));
    }
    let (Some(m), Some(fx)) = (a.macho, a.fixups) else {
        anyhow::bail!("Das Programm konnte nicht analysiert werden");
    };
    if a.dylibs.iter().any(|d| d.contains("/AppKit.framework/") || d.contains("/Cocoa.framework/") || d.contains("/SwiftUI.framework/")) {
        objc::WINDOWED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    arm::set_mode(a.arm);
    let r = rt::run_image(&m, &fx, binary, args);
    arm::set_mode(false);
    r
}

pub(crate) fn display_name(sym: &str) -> String {
    shims::table::normalize(sym).to_string()
}

const LIBSYSTEM_ALIASES: &[&str] = &[
    "/usr/lib/libSystem.B.dylib",
    "/usr/lib/libSystem.dylib",
    "/usr/lib/libc.dylib",
    "/usr/lib/libm.dylib",
    "/usr/lib/libdl.dylib",
    "/usr/lib/libpthread.dylib",
    "/usr/lib/libinfo.dylib",
    "/usr/lib/libgcc_s.1.dylib",
    "/usr/lib/libc++.1.dylib",
    "/usr/lib/libc++abi.dylib",
    "/usr/lib/libicucore.A.dylib",
];

/// Frameworks whose (implemented) subset is provided by the `objc` module.
const OBJC_FRAMEWORKS: &[&str] = &[
    "/usr/lib/libobjc.A.dylib",
    "/usr/lib/libobjc.dylib",
    "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation",
    "/System/Library/Frameworks/Foundation.framework/Foundation",
    "/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit",
    "/System/Library/Frameworks/AppKit.framework/AppKit",
    "/System/Library/Frameworks/Cocoa.framework/Versions/A/Cocoa",
    "/System/Library/Frameworks/Cocoa.framework/Cocoa",
    "/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation",
    "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation",
    "/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics",
    "/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics",
    "/System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices",
    "/System/Library/Frameworks/CoreServices.framework/Versions/A/CoreServices",
    "/System/Library/Frameworks/CoreServices.framework/CoreServices",
    "/System/Library/Frameworks/CoreVideo.framework/Versions/A/CoreVideo",
    "/System/Library/Frameworks/CoreVideo.framework/CoreVideo",
    "/System/Library/Frameworks/QuartzCore.framework/Versions/A/QuartzCore",
    "/System/Library/Frameworks/QuartzCore.framework/QuartzCore",
    "/System/Library/Frameworks/ServiceManagement.framework/Versions/A/ServiceManagement",
    "/System/Library/Frameworks/ServiceManagement.framework/ServiceManagement",
    "/System/Library/Frameworks/Carbon.framework/Versions/A/Carbon",
    "/System/Library/Frameworks/Carbon.framework/Carbon",
    "/System/Library/Frameworks/EventKit.framework/Versions/A/EventKit",
];

fn is_emulated_lib(path: &str) -> bool {
    LIBSYSTEM_ALIASES.contains(&path) || path.starts_with("/usr/lib/system/") || OBJC_FRAMEWORKS.contains(&path) || is_replaced_lib(path)
}

/// Part of macOS itself: without an own version its functions end the program only when called,
/// its classes are placeholders.
fn is_system_lib(path: &str) -> bool {
    (path.starts_with("/System/") || path.starts_with("/usr/lib/")) && !path.contains("/SwiftUI.framework/")
}
/// Bundled frameworks that make no sense on Windows and are replaced by do-nothing classes:
/// Sparkle updates Mac apps.
fn is_replaced_lib(path: &str) -> bool {
    path.contains("/Sparkle.framework/")
}

/// True if the binary links AppKit/Cocoa (a windowed program).
pub fn is_gui_binary(binary: &Path) -> bool {
    let Ok(data) = std::fs::read(binary) else { return false };
    analyze(&data, None).is_ok_and(|a| {
        a.dylibs.iter().any(|d| {
            let p = d.to_ascii_lowercase();
            p.contains("/appkit.framework/") || p.contains("/cocoa.framework/")
        })
    })
}

/// Take the last fatal runtime error message of a guest run (for an error dialog).
pub fn take_fatal_error() -> Option<String> {
    shims::misc::take_fatal_error()
}

fn describe_lib(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    let name = base
        .trim_end_matches(".dylib")
        .split(".framework")
        .next()
        .unwrap_or(base)
        .to_string();
    let p = path.to_ascii_lowercase();
    let kind = if ["appkit", "cocoa", "swiftui", "carbon", "uikit"].iter().any(|k| p.contains(&format!("/{k}.framework"))) {
        "macOS-Oberfläche"
    } else if p.contains("/foundation.framework") || p.contains("/corefoundation.framework") {
        "Objective-C/Swift-Grundbibliothek"
    } else if ["metal", "opengl", "quartzcore", "coregraphics", "coreimage", "coretext", "imageio", "corevideo"]
        .iter()
        .any(|k| p.contains(&format!("/{k}.framework")))
    {
        "Grafik"
    } else if ["coreaudio", "audiotoolbox", "avfoundation", "coremedia", "audiounit", "videotoolbox"]
        .iter()
        .any(|k| p.contains(&format!("/{k}.framework")))
    {
        "Audio/Video"
    } else if p.contains("libobjc") {
        "Objective-C-Laufzeit"
    } else if p.contains("libswift") {
        "Swift-Laufzeit"
    } else if p.contains("libc++") || p.contains("libstdc++") {
        "C++-Standardbibliothek"
    } else if p.contains("qt") && (p.contains(".framework") || p.contains("libqt")) {
        "Qt-Oberfläche"
    } else if p.starts_with("@rpath") || p.starts_with("@executable_path") || p.starts_with("@loader_path") {
        "mitgelieferte Programmbibliothek"
    } else if p.contains(".framework/") {
        "macOS-Framework"
    } else {
        "Bibliothek"
    };
    format!("{name} ({kind})")
}

fn missing_dylib_reason(missing: &[String]) -> String {
    let mut seen = Vec::new();
    for m in missing {
        let d = describe_lib(m);
        if !seen.contains(&d) {
            seen.push(d);
        }
    }
    let shown: Vec<&str> = seen.iter().take(6).map(|s| s.as_str()).collect();
    let gui = missing.iter().any(|m| {
        let p = m.to_ascii_lowercase();
        p.contains("appkit") || p.contains("cocoa") || p.contains("swiftui") || p.contains("qtgui") || p.contains("qtwidgets")
    });
    format!(
        "Das Programm benötigt macOS-Bibliotheken, die Machdock nicht nachbildet: {}{}.{} \
         Ausführbar sind derzeit Kommandozeilenprogramme (libSystem) sowie einfachere Objective-C- und Swift-Programme mit Foundation/AppKit.",
        shown.join(", "),
        if seen.len() > shown.len() { format!(" und {} weitere", seen.len() - shown.len()) } else { String::new() },
        if gui { " Es handelt sich um ein Programm mit grafischer Oberfläche." } else { "" }
    )
}

struct Analysis<'a> {
    archs: Vec<String>,
    has_x86_64: bool,
    dylibs: Vec<String>,
    missing_dylibs: Vec<String>,
    missing_symbols: Vec<String>,
    missing_symbol_total: usize,
    blockers: Vec<String>,
    arm: bool,
    macho: Option<MachO<'a>>,
    fixups: Option<macho::Fixups>,
}

fn analyze<'a>(data: &'a [u8], binary: Option<&Path>) -> Result<Analysis<'a>> {
    let slices = macho::slices(data)?;
    let archs: Vec<String> = slices.iter().map(|s| macho::cpu_name(s.cpu, s.sub)).collect();
    // Intel code runs directly; a program without it is interpreted in its arm64 form
    let arm = slices.iter().find(|s| s.cpu == macho::CPU_ARM64 && s.sub & 0xFF != 2);
    // MACHDOCK_ARCH=arm64 (for tests) prefers the arm64 form of a program that has both
    let force = arm.is_some() && std::env::var_os("MACHDOCK_ARCH").is_some_and(|v| v == "arm64");
    let x86 = slices.iter().find(|s| s.cpu == macho::CPU_X86_64 && !force).or(arm);
    let mut a = Analysis {
        arm: x86.is_some_and(|s| s.cpu == macho::CPU_ARM64),
        archs: archs.clone(),
        has_x86_64: x86.is_some(),
        dylibs: Vec::new(),
        missing_dylibs: Vec::new(),
        missing_symbols: Vec::new(),
        missing_symbol_total: 0,
        blockers: Vec::new(),
        macho: None,
        fixups: None,
    };
    let Some(x86) = x86 else {
        let msg = if slices.iter().any(|s| s.cpu == macho::CPU_ARM64) {
            "Nur für Apple-Silicon mit Zeigersignaturen (arm64e) gebaut – das führt Machdock nicht aus.".to_string()
        } else {
            format!(
                "Architektur {} wird nicht unterstützt – Machdock kann nur 64-Bit-Intel-Programme (x86_64) ausführen.",
                archs.join(", ")
            )
        };
        a.blockers.push(msg);
        return Ok(a);
    };
    let m = MachO::parse(x86.data)?;
    a.dylibs = m.dylibs.iter().map(|d| d.path.clone()).collect();
    if m.filetype != macho::MH_EXECUTE {
        let what = match m.filetype {
            6 => "eine Bibliothek (dylib)",
            8 => "ein Plug-in (bundle)",
            1 => "eine Objektdatei",
            _ => "keine ausführbare Datei",
        };
        a.blockers.push(format!("Die Datei ist {what} und kein eigenständig startbares Programm."));
    }
    match m.entry {
        macho::Entry::Main { .. } => {
            if m.entry_vmaddr().is_none() {
                a.blockers.push("Der Einsprungpunkt des Programms ist ungültig.".into());
            }
        }
        macho::Entry::UnixThread => a.blockers.push(
            "Das Programm nutzt das veraltete Startformat LC_UNIXTHREAD (sehr alte macOS-Version oder statisch gelinkt) \
             – das unterstützt Machdock nicht."
                .into(),
        ),
        macho::Entry::None if m.filetype == macho::MH_EXECUTE => {
            a.blockers.push("Das Programm hat keinen Einsprungpunkt (LC_MAIN).".into())
        }
        macho::Entry::None => {}
    }
    if m.encrypted {
        a.blockers.push("Das Programm ist verschlüsselt (App-Store-/FairPlay-Schutz) und kann nicht geladen werden.".into());
    }
    let exe_dir = binary.and_then(Path::parent);
    let shipped = |p: &str| exe_dir.is_some_and(|d| images::locate(p, d, d, &images::rpath_list(&m, d)).is_some());
    for d in &m.dylibs {
        if !is_emulated_lib(&d.path) && d.kind != DylibKind::Weak && !a.missing_dylibs.contains(&d.path) && !shipped(&d.path) {
            a.missing_dylibs.push(d.path.clone());
        }
    }
    match m.fixups() {
        Ok(fx) => {
            let mut seen = std::collections::HashSet::new();
            for imp in &fx.imports {
                // Only report symbols expected from libSystem (or flat lookup); symbols of
                // missing frameworks are already covered by `missing_dylibs`.
                let from_emulated = match imp.lib_ordinal {
                    o if o >= 1 => m.dylibs.get(o as usize - 1).is_some_and(|d| is_emulated_lib(&d.path)),
                    -2 | -3 => true,
                    _ => false, // self / main executable
                };
                if !from_emulated || imp.weak || objc::knows_symbol(&imp.name) || shims::table::lookup(&imp.name).is_some() {
                    continue;
                }
                let n = objc::display_symbol(&imp.name).unwrap_or_else(|| display_name(&imp.name));
                if seen.insert(n.clone()) {
                    a.missing_symbol_total += 1;
                    if a.missing_symbols.len() < 50 {
                        a.missing_symbols.push(n);
                    }
                }
            }
            a.fixups = Some(fx);
        }
        Err(e) => a.blockers.push(format!("Die Bindungsinformationen des Programms werden nicht unterstützt: {e:#}")),
    }
    a.macho = Some(m);
    Ok(a)
}

/// Developer aid (`--survey <binary>…`): what the programs need and Machdock does not have yet.
/// Lines: binary, kind (`arch`/`lib`/`sym`/`sel`), library, name.
pub fn survey(binary: &Path) -> Result<()> {
    let data = std::fs::read(binary)?;
    let who = binary.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let slices = macho::slices(&data)?;
    println!("{who}\tarch\t\t{}", slices.iter().map(|s| macho::cpu_name(s.cpu, s.sub)).collect::<Vec<_>>().join(","));
    let Some(x) = slices.iter().find(|s| s.cpu == macho::CPU_X86_64) else { return Ok(()) };
    let m = MachO::parse(x.data)?;
    let lib = |o: i32| if o >= 1 { m.dylibs.get(o as usize - 1).map_or("?", |d| d.path.as_str()) } else { "flat" };
    for d in &m.dylibs {
        let have = is_emulated_lib(&d.path);
        println!("{who}\tlib\t{}\t{}", if have { "da" } else if d.kind == DylibKind::Weak { "schwach" } else { "fehlt" }, d.path);
    }
    for i in &m.fixups()?.imports {
        if i.lib_ordinal != 0 && !objc::knows_symbol(&i.name) && shims::table::lookup(&i.name).is_none() {
            println!("{who}\t{}\t{}\t{}", if i.weak { "weaksym" } else { "sym" }, lib(i.lib_ordinal as i32), i.name);
        }
    }
    let known = objc::host_selectors();
    let at = |va: u64| m.segments.iter().find(|s| va >= s.vmaddr && va < s.vmaddr + s.filesize).map(|s| (va - s.vmaddr + s.fileoff) as usize);
    let base = m.segments.iter().find(|s| s.name == "__TEXT").map_or(0, |s| s.vmaddr);
    for s in m.sections.iter().filter(|s| s.sectname == "__objc_selrefs") {
        for k in 0..s.size / 8 {
            let Some(v) = at(s.addr + 8 * k).and_then(|o| x.data.get(o..o + 8)) else { continue };
            let v = u64::from_le_bytes(v.try_into().unwrap()) & 0xF_FFFF_FFFF;
            let Some(t) = at(if v < base { v + base } else { v }).and_then(|o| x.data.get(o..)) else { continue };
            let t = String::from_utf8_lossy(&t[..t.iter().position(|b| *b == 0).unwrap_or(0)]);
            if !known.contains(&*t) {
                println!("{who}\tsel\t\t{t}");
            }
        }
    }
    Ok(())
}
