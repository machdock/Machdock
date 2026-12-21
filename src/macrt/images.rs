//! Loading a program together with the libraries it ships (`@rpath/…dylib`,
//! `Contents/Frameworks`), above all the Swift runtime (`libswift*.dylib`).
//!
//! Libraries are mapped with the same loader as the program. System libraries are
//! never loaded: their symbols come from `shims` and `objc`.

use super::loader::{self, Loaded, Resolution};
use super::macho::{self, DylibKind, Export, Import, MachO, Section};
use super::{is_emulated_lib, objc, shims};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where an image's library ordinal points.
#[derive(Clone, Copy, PartialEq)]
enum Dep {
    Image(usize),
    Host,
}

pub struct Image {
    pub path: CString,
    pub base: usize,
    pub size: usize,
    pub slide: u64,
    pub sections: Vec<Section>,
    exports: HashMap<String, Export>,
    deps: Vec<Dep>,
}

impl Image {
    fn addr_of(&self, name: &str) -> Option<usize> {
        match self.exports.get(name)? {
            Export::Addr(a) => Some(a.wrapping_add(self.slide) as usize),
            Export::Abs(a) => Some(*a as usize),
            Export::Reexport(..) => None,
        }
    }
}

static IMAGES: Mutex<Vec<Image>> = Mutex::new(Vec::new());

/// Run `f` with all loaded images. Never call guest code inside `f`.
pub fn images<R>(f: impl FnOnce(&Vec<Image>) -> R) -> R {
    f(&IMAGES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A symbol exported by image `i` (following re-exports).
fn lookup_in(list: &[Image], i: usize, name: &str, depth: u32) -> Option<usize> {
    let img = list.get(i)?;
    if depth > 8 {
        return None;
    }
    match img.exports.get(name)? {
        Export::Addr(a) => Some(a.wrapping_add(img.slide) as usize),
        Export::Abs(a) => Some(*a as usize),
        Export::Reexport(ord, other) => match img.deps.get((*ord as usize).checked_sub(1)?)? {
            Dep::Image(j) => lookup_in(list, *j, other, depth + 1),
            Dep::Host => host_symbol(other),
        },
    }
}

/// `raw` (with leading underscore) in any loaded image.
pub fn find_symbol(raw: &str) -> Option<usize> {
    images(|l| (0..l.len()).find_map(|i| lookup_in(l, i, raw, 0)))
}

pub fn host_symbol(raw: &str) -> Option<usize> {
    objc::resolve_symbol(raw).or_else(|| shims::table::lookup(raw)).or_else(|| objc::cf::named_const(raw))
}

/// (file name, nearest exported symbol, offset) for an address inside a loaded image.
pub fn describe_addr(addr: usize) -> Option<(String, String, usize)> {
    let list = IMAGES.try_lock().ok()?;
    let img = list.iter().find(|i| addr >= i.base && addr < i.base + i.size)?;
    let (name, at) = nearest(img, addr).unwrap_or((String::new(), img.base));
    let file = img.path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or("").to_string();
    Some((file, name, addr - at))
}

/// Whether the address lies inside a loaded image.
pub fn contains(addr: usize) -> bool {
    images(|l| l.iter().any(|i| addr >= i.base && addr + 40 <= i.base + i.size))
}

/// Nearest exported symbol at or below `addr`.
pub fn nearest(img: &Image, addr: usize) -> Option<(String, usize)> {
    img.exports
        .keys()
        .filter_map(|n| img.addr_of(n).map(|a| (n, a)))
        .filter(|&(_, a)| a <= addr && a >= img.base)
        .max_by_key(|&(_, a)| a)
        .map(|(n, a)| (n.clone(), a))
}

/// Find a library the way dyld does (@rpath, @executable_path, @loader_path).
pub fn locate(dylib: &str, loader_dir: &Path, exe_dir: &Path, rpaths: &[(String, PathBuf)]) -> Option<PathBuf> {
    let expand = |p: &str, from: &Path| -> Option<PathBuf> {
        if let Some(r) = p.strip_prefix("@executable_path") {
            Some(exe_dir.join(r.trim_start_matches('/')))
        } else {
            p.strip_prefix("@loader_path").map(|r| from.join(r.trim_start_matches('/')))
        }
    };
    let mut cands = Vec::new();
    if let Some(rest) = dylib.strip_prefix("@rpath/") {
        for (rp, from) in rpaths {
            if let Some(d) = expand(rp, from) {
                cands.push(d.join(rest));
            }
        }
        cands.push(exe_dir.join("../Frameworks").join(rest));
    } else if let Some(p) = expand(dylib, loader_dir) {
        cands.push(p);
    }
    if is_cxx(dylib) {
        return super::swiftrt::find(CXX);
    }
    let file = dylib.rsplit('/').next().unwrap_or(dylib);
    if file.starts_with("libswift") && file.ends_with(".dylib") {
        cands.push(exe_dir.join("../Frameworks").join(file));
    }
    let provided = file.starts_with("libswift") && file.ends_with(".dylib")
        || matches!(file, "SwiftUI" | "Combine") && dylib.starts_with("/System/Library/Frameworks/");
    cands.into_iter().find(|c| c.is_file()).or_else(|| provided.then(|| super::swiftrt::find(file)).flatten())
}

/// libc++, libc++abi and the unwinder in one library (`runtime/cxx`).
const CXX: &str = "libc++.1.dylib";
fn is_cxx(path: &str) -> bool {
    matches!(path, "/usr/lib/libc++.1.dylib" | "/usr/lib/libc++abi.dylib")
}
/// Exceptions: the versions of that library win over the stand-ins that end the program.
fn is_exception_symbol(n: &str) -> bool {
    n.starts_with("__Unwind_") || n.starts_with("___cxa_") && !n.starts_with("___cxa_atexit") || n.starts_with("_OBJC_EHTYPE_")
        || matches!(n, "___gxx_personality_v0" | "___objc_personality_v0" | "_objc_exception_throw" | "_objc_exception_rethrow" | "_objc_begin_catch"
            | "_objc_end_catch" | "_objc_terminate" | "_objc_ehtype_vtable")
}

pub fn rpath_list(m: &MachO, dir: &Path) -> Vec<(String, PathBuf)> {
    m.rpaths.iter().map(|r| (r.clone(), dir.to_path_buf())).collect()
}

struct Ctx {
    exe_dir: PathBuf,
    by_path: HashMap<PathBuf, Option<usize>>,
    loaded: Vec<Loaded>,
    trap: usize,
}

/// Loads the program and its libraries; the result is in initialisation order
/// (dependencies first, the program last).
pub fn load_process(m: &MachO, fx: &macho::Fixups, binary: &Path, trap: usize) -> Result<Vec<Loaded>> {
    clear();
    let exe_dir = binary.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut cx = Ctx { exe_dir: exe_dir.clone(), by_path: HashMap::new(), loaded: Vec::new(), trap };
    let rp = rpath_list(m, &exe_dir);
    if m.dylibs.iter().any(|d| d.path.contains("/libobjc.") || d.path.contains("Foundation.framework/"))
        && let Some(lib) = super::swiftrt::find(CXX)
    {
        load_cxx(&mut cx, &lib)?;
    }
    // The Dispatch and Foundation libraries name Combine only weakly: it has to be there before them.
    let swift = |d: &macho::Dylib| d.path.contains("/Combine.framework/") || d.path.contains("/SwiftUI.framework/");
    if m.dylibs.iter().any(swift) && let Some(lib) = super::swiftrt::find("Combine") {
        load_layer(&mut cx, &lib, 1)?;
    }
    load_image(&mut cx, m, fx, binary, &exe_dir, &rp, 0)?;
    objc::set_thrower(find_symbol("_objc_exception_throw").unwrap_or(0));
    Ok(cx.loaded)
}

/// A library of the Swift set, loaded although no load command names it.
fn load_layer(cx: &mut Ctx, file: &Path, depth: u32) -> Result<()> {
    let key = std::fs::canonicalize(file).unwrap_or(file.to_path_buf());
    cx.by_path.insert(key.clone(), None);
    let data = std::fs::read(file)?;
    let slices = macho::slices(&data)?;
    let Some(x86) = macho::pick(&slices) else { return Ok(()) };
    let m = MachO::parse(x86.data)?;
    let dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    let i = load_image(cx, &m, &m.fixups()?, file, &dir, &rpath_list(&m, &dir), depth).with_context(|| format!("{} konnte nicht geladen werden", file.display()))?;
    cx.by_path.insert(key, Some(i));
    Ok(())
}

/// Objective-C programs get real exceptions from the C++ library, whether they name it or not.
fn load_cxx(cx: &mut Ctx, lib: &Path) -> Result<()> {
    let data = std::fs::read(lib)?;
    let m = MachO::parse(&data)?;
    let dir = lib.parent().unwrap_or(Path::new(".")).to_path_buf();
    let key = std::fs::canonicalize(lib).unwrap_or(lib.to_path_buf());
    let i = load_image(cx, &m, &m.fixups()?, lib, &dir, &[], 1).context("libc++ konnte nicht geladen werden")?;
    cx.by_path.insert(key, Some(i));
    Ok(())
}

fn load_image(
    cx: &mut Ctx,
    m: &MachO,
    fx: &macho::Fixups,
    path: &Path,
    dir: &Path,
    rpaths: &[(String, PathBuf)],
    depth: u32,
) -> Result<usize> {
    if depth > 64 {
        bail!("Bibliotheken sind zu tief verschachtelt");
    }
    let mut deps = Vec::with_capacity(m.dylibs.len());
    for d in &m.dylibs {
        if is_emulated_lib(&d.path) && !is_cxx(&d.path) {
            deps.push(Dep::Host);
            continue;
        }
        let Some(file) = locate(&d.path, dir, &cx.exe_dir, rpaths) else {
            // System frameworks without an own implementation: functions are bound to
            // stubs that name themselves when called.
            deps.push(Dep::Host);
            if d.kind != DylibKind::Weak && d.path.starts_with('@') {
                bail!("Die mitgelieferte Bibliothek {} fehlt", d.path);
            }
            continue;
        };
        // A Swift library the app brings along may lack code for this processor (apps for both kinds of
        // Mac often carry the Intel code only): Machdock's own copy takes its place.
        let lacks = |f: &Path| std::fs::read(f).ok().is_some_and(|b| macho::slices(&b).is_ok_and(|s| macho::pick(&s).is_none()));
        let file = match file.file_name().map(|n| n.to_string_lossy().into_owned()) {
            Some(n) if n.starts_with("libswift") && lacks(&file) => super::swiftrt::find(&n).unwrap_or(file),
            _ => file,
        };
        let key = std::fs::canonicalize(&file).unwrap_or(file.clone());
        if let Some(known) = cx.by_path.get(&key) {
            deps.push(known.map_or(Dep::Host, Dep::Image));
            continue;
        }
        cx.by_path.insert(key.clone(), None);
        let data = std::fs::read(&file).with_context(|| format!("{} konnte nicht gelesen werden", file.display()))?;
        let slices = macho::slices(&data)?;
        let Some(x86) = macho::pick(&slices) else {
            if d.kind == DylibKind::Weak {
                deps.push(Dep::Host);
                continue;
            }
            bail!("{} enthält keinen {}", file.display(), if super::arm::mode() { "Code für Apple-Chips (arm64)" } else { "Intel-Code" });
        };
        let lm = MachO::parse(x86.data)?;
        let lfx = lm.fixups()?;
        let ldir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut lrp = rpath_list(&lm, &ldir);
        lrp.extend(rpaths.iter().cloned());
        let i = load_image(cx, &lm, &lfx, &file, &ldir, &lrp, depth + 1)
            .with_context(|| format!("{} konnte nicht geladen werden", file.display()))?;
        cx.by_path.insert(key, Some(i));
        deps.push(Dep::Image(i));
    }
    // Machdock's SwiftUI is linked without naming what it needs.
    if path.file_name().is_some_and(|n| n == "SwiftUI") {
        for name in ["_Concurrency", "Foundation", "CoreGraphics", "Observation", "SwiftNew", "FoundationNew", "UniformTypeIdentifiers", "CoreTransferable", "Symbols", "DeveloperToolsSupport", "AppKit"] {
            let Some(file) = super::swiftrt::find(&format!("libswift{name}.dylib")) else { continue };
            let key = std::fs::canonicalize(&file).unwrap_or(file.clone());
            if !cx.by_path.contains_key(&key) {
                load_layer(cx, &file, depth + 1)?;
            }
        }
    }
    // Newer SDKs put the Swift side of a framework into the framework itself; Machdock has it as a library.
    if m.dylibs.iter().any(|d| d.path.ends_with("/libswiftCore.dylib")) {
        let names = m.dylibs.iter().filter_map(|d| d.path.strip_prefix("/System/Library/Frameworks/")?.split(".framework/").next());
        // They need the finished Foundation library; a later image loads them if it is not there yet.
        let based = |cx: &Ctx| cx.by_path.iter().any(|(p, i)| i.is_some() && p.file_name().is_some_and(|n| n == "libswiftFoundation.dylib"));
        // The parts of Foundation that are newer than its open source library are a library of Machdock.
        for name in names.flat_map(|n| [n].into_iter().chain(if n == "Foundation" { &["SwiftNew", "FoundationNew"][..] } else { &[] }.iter().copied())) {
            let Some(file) = super::swiftrt::find(&format!("libswift{name}.dylib")) else { continue };
            let key = std::fs::canonicalize(&file).unwrap_or(file.clone());
            if !cx.by_path.contains_key(&key) && (!name.ends_with("New") || based(cx)) {
                load_layer(cx, &file, depth + 1)?;
            }
        }
    }

    let exports = m.export_table().unwrap_or_default();
    let trace = std::env::var_os("MACHDOCK_MACRT_TRACE").is_some();
    let resolve = |imp: &Import, slide: u64| -> Resolution {
        // Swift 6 keeps constant arrays in the program; the older library knows their base class only.
        // A few other parts are in a different module here than in Apple's libraries.
        let name = match imp.name.as_str() {
            "_$ss20__StaticArrayStorageCN" => "_$ss28__ContiguousArrayStorageBaseCN",
            "_$s11Observation12ObservationsVyACyxq_GxyYbq_YKYAccfC" => "_$s11Observation12ObservationsVyACyxq_GxyKccfC",
            "_$ss18EnumeratedSequenceVyxGSlsSlRzrlMc" => "_$ss18EnumeratedSequenceVyxGSl8SwiftNewSlRzrlMc",
            "_$ss18EnumeratedSequenceVyxGSksSkRzrlMc" => "_$ss18EnumeratedSequenceVyxGSk8SwiftNewSkRzrlMc",
            "_$sSo6CGRectVSH12CoreGraphicsMc" => "_$sSo6CGRectVSH13FoundationNewMc",
            "_$s7SwiftUI17EnvironmentValuesVAAE24symbolColorRenderingModeAA06SymbolfgH0VSgvg" => "_$s7SwiftUI17EnvironmentValuesV24symbolColorRenderingModeAA06SymbolfgH0VSgvg",
            "_$s7SwiftUI17EnvironmentValuesVAAE24symbolColorRenderingModeAA06SymbolfgH0VSgvs" => "_$s7SwiftUI17EnvironmentValuesV24symbolColorRenderingModeAA06SymbolfgH0VSgvs",
            "_$s7SwiftUI17EnvironmentValuesVAAE24symbolColorRenderingModeAA06SymbolfgH0VSgvpMV" => "_$s7SwiftUI17EnvironmentValuesV24symbolColorRenderingModeAA06SymbolfgH0VSgvpMV",
            n => n,
        };
        let own = || match exports.get(name) {
            Some(Export::Addr(a)) => Some(a.wrapping_add(slide) as usize),
            Some(Export::Abs(a)) => Some(*a as usize),
            _ => None,
        };
        let dep = (imp.lib_ordinal >= 1).then(|| deps.get(imp.lib_ordinal as usize - 1).copied()).flatten();
        let found = match dep {
            Some(Dep::Image(i)) => images(|l| lookup_in(l, i, name, 0)).or_else(|| find_symbol(name)).or_else(|| (name.starts_with("_$s") || name.starts_with("_swift_")).then(|| host_symbol(name)).flatten()),
            Some(Dep::Host) if is_class_symbol(name) || is_exception_symbol(name) => find_symbol(name).or_else(|| host_symbol(name)),
            Some(Dep::Host) => host_symbol(name).or_else(|| find_symbol(name)),
            None => find_symbol(name).or_else(own).or_else(|| host_symbol(name)),
        };
        // arm64: functions whose calling convention cannot be bridged by registers alone
        let found = if super::arm::mode() && found.is_none_or(|a| super::arm::image_of(a as u64).is_none()) {
            super::arm::import(name, &|n| host_symbol(n)).or(found)
        } else {
            found
        };
        if let Some(a) = found {
            super::arm::calls_name(a, name);
        }
        match found {
            Some(a) => Resolution::Addr(a),
            // `__swift_FORCE_LOAD_$_…` only forces linking; its address is never used.
            // Likewise requirements added to a protocol later: the Swift library skips empty entries.
            None if imp.weak || name.contains("_FORCE_LOAD_$_") || (name.starts_with("_$s") && ["Tq", "Tl", "Tb", "Tn", "TL"].iter().any(|s| name.ends_with(s))) => {
                if trace {
                    eprintln!("[macrt] {}: fehlt {name} (schwach)", path.file_name().unwrap_or_default().to_string_lossy());
                }
                Resolution::Null
            }
            None => {
                if trace {
                    eprintln!("[macrt] {}: fehlt {name}", path.file_name().unwrap_or_default().to_string_lossy());
                }
                Resolution::Trap
            }
        }
    };
    let register = |base: usize, size: usize, slide: u64| objc::register_image(m, base, size, slide);
    let loaded = loader::load(m, fx, &resolve, cx.trap, &register)?;
    let img = Image {
        path: CString::new(path.to_string_lossy().replace('\0', "")).unwrap_or_default(),
        base: loaded.base,
        size: loaded.size,
        slide: loaded.slide,
        sections: m.sections.clone(),
        exports,
        deps,
    };
    cx.loaded.push(loaded);
    let mut l = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    l.push(img);
    Ok(l.len() - 1)
}

fn is_class_symbol(n: &str) -> bool {
    n.starts_with("_OBJC_CLASS_$_") || n.starts_with("_OBJC_METACLASS_$_")
}

pub fn clear() {
    super::arm::clear();
    shims::sysext::reset();
    IMAGES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
