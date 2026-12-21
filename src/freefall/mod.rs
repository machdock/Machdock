//! Freefall on Windows: the original macOS app's surfaces (menu-bar popover,
//! companion overlay, Settings, History, onboarding, consent) re-implemented
//! with Win32 layered windows, drawn on the CPU with tiny-skia and cosmic-text.
//!
//! Ported from Freefall (https://github.com/walidboulanouar/freefall), app/Sources,
//! MIT License, Copyright (c) 2026 Freefall contributors. See THIRD_PARTY_NOTICES.md.

pub mod app;
pub mod audio;
pub mod bg;
pub mod comps;
pub mod disclosure;
pub mod form;
pub mod gfx;
pub mod history;
pub mod model;
pub mod onboarding;
pub mod overlay;
pub mod popover;
pub mod settings;
pub mod state;
pub mod surface;
pub mod sys;
pub mod theme;
pub mod tray;
pub mod ui;
pub mod win;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Runs the installed Freefall app from `install_dir` (`machdock.exe --brain-app <dir>`).
/// A second launch shows the running instance instead (like reopening a Mac app).
pub fn run(install_dir: PathBuf) -> Result<(), String> {
    let info = crate::pybrain::read_info(&install_dir).map_err(|e| format!("{e:#}"))?;
    crate::pybrain::refresh_overlay(&install_dir);
    let title = format!("{} {}", app::OWNER_TITLE, install_dir.display());
    if !single_instance(&install_dir) {
        win::signal_running(&title);
        return Ok(());
    }
    let app = Rc::new(RefCell::new(app::App::new(install_dir, info)));
    let a2 = app.clone();
    win::init(
        &title,
        Box::new(move |ev| match a2.try_borrow_mut() {
            Ok(mut a) => {
                a.on_event(ev);
                true
            }
            // Re-entered from inside the app (ShowWindow, a menu): handled after it returns.
            Err(_) => false,
        }),
    );
    app.borrow_mut().launch();
    win::run_loop();
    Ok(())
}

/// One instance per install: a named mutex held for the life of the process.
fn single_instance(dir: &std::path::Path) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let key: u64 = dir.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let name: Vec<u16> = format!("Local\\MachdockFreefall-{key:016x}").encode_utf16().chain(Some(0)).collect();
    // SAFETY: the handle is intentionally leaked so the mutex lives until exit.
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !(h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS)
    }
}
