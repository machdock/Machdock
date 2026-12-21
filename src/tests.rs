//! Smoke tests against synthetic bundles. Set MACHDOCK_TESTAPPS to a folder with
//! native.zip / electron.zip / java.zip / wine.zip (and optionally *.dmg).

use crate::dmg;
use crate::model::*;
use std::path::PathBuf;

fn dir() -> Option<PathBuf> {
    std::env::var_os("MACHDOCK_TESTAPPS").map(PathBuf::from)
}

fn open(name: &str) -> Option<OpenedImage> {
    let p = dir()?.join(name);
    if !p.exists() {
        return None;
    }
    let img = dmg::open(&p, &|_| {}).expect("open failed");
    for a in &img.apps {
        eprintln!(
            "{name}: {} v{:?} id={:?} kind={:?} archs={:?} icon={} support={:?} min={:?}",
            a.name,
            a.version,
            a.bundle_id,
            a.kind,
            a.archs,
            a.icon.as_ref().map(|i| format!("{}x{}", i.width, i.height)).unwrap_or("-".into()),
            a.kind.support(),
            a.min_macos
        );
    }
    eprintln!("{name}: notes={:?}", img.notes);
    Some(img)
}

#[test]
fn native() {
    let Some(img) = open("native.zip") else { return };
    let a = &img.apps[0];
    assert_eq!(a.kind, AppKind::Native);
    assert!(a.archs.contains(&Arch::X86_64) && a.archs.contains(&Arch::Arm64));
    assert!(a.icon.is_some());
}

#[test]
fn electron() {
    let Some(img) = open("electron.zip") else { return };
    match &img.apps[0].kind {
        AppKind::Electron { version, .. } => assert_eq!(version.as_deref(), Some("33.2.1")),
        k => panic!("expected electron, got {k:?}"),
    }
}

#[test]
fn java() {
    let Some(img) = open("java.zip") else { return };
    match &img.apps[0].kind {
        AppKind::Java { main_class, .. } => assert_eq!(main_class.as_deref(), Some("de.example.Main")),
        k => panic!("expected java, got {k:?}"),
    }
}

#[test]
fn wine() {
    let Some(img) = open("wine.zip") else { return };
    match &img.apps[0].kind {
        AppKind::WineWrapped { exes } => {
            assert!(exes[0].ends_with("Solitaire.exe"), "{exes:?}");
        }
        k => panic!("expected wine, got {k:?}"),
    }
}

#[test]
fn real_dmgs() {
    let Some(d) = dir() else { return };
    for e in std::fs::read_dir(d).unwrap().flatten() {
        if e.path().extension().map(|x| x == "dmg").unwrap_or(false) {
            let name = e.file_name().to_string_lossy().to_string();
            let img = open(&name).unwrap();
            assert!(!img.apps.is_empty(), "no app found in {name}");
        }
    }
}

/// Opens every DMG in `MACHDOCK_DMG_DIR` with the native reader (no 7-Zip fallback allowed).
#[test]
fn native_dmgs() {
    let Some(dir) = std::env::var_os("MACHDOCK_DMG_DIR") else { return };
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("dmg") { continue; }
        let t = std::time::Instant::now();
        let img = crate::dmg::open(&p, &|_| {}).unwrap_or_else(|err| panic!("{}: {err:#}", p.display()));
        eprintln!("{}: {:.1}s apps={:?} notes={:?}", p.display(), t.elapsed().as_secs_f32(),
            img.apps.iter().map(|a| (&a.name, a.kind.label())).collect::<Vec<_>>(), img.notes);
        assert!(!img.apps.is_empty(), "{}: keine App gefunden", p.display());
        assert!(!img.notes.iter().any(|n| n.contains("7-Zip wurde stattdessen")), "{}: 7-Zip-Fallback", p.display());
        let _ = std::fs::remove_dir_all(&img.extract_dir);
    }
}

/// Installs the synthetic native app through the runtime path into the portable
/// `Installed_Apps` folder and removes it again (also creates/removes a Start menu
/// shortcut and an HKCU uninstall entry). Opt-in: MACHDOCK_INSTALL_TEST=1.
#[test]
fn install_native_portable() {
    if std::env::var_os("MACHDOCK_INSTALL_TEST").is_none() { return; }
    let Some(img) = open("native.zip") else { return };
    let app = &img.apps[0];
    let inst = crate::install::install(app, &|_| {}).expect("install failed");
    eprintln!("installed: {inst:#?}");
    let root = crate::install::portable_root().expect("portable root");
    assert!(inst.install_dir.starts_with(&root), "not in Installed_Apps: {}", inst.install_dir.display());
    assert!(inst.launch_args.starts_with("--run "));
    assert!(inst.install_dir.join(format!("{}.app", app.name)).join("Contents").is_dir());
    assert!(crate::install::list_installed().iter().any(|a| a.id == inst.id));
    crate::install::uninstall(&inst.id).expect("uninstall failed");
    assert!(!inst.install_dir.exists());
    let _ = std::fs::remove_dir_all(&img.extract_dir);
}
