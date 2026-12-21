//! `machdock --run <App.app | binary> [args…]`: start a Mac program through the Machdock runtime.

use std::path::{Path, PathBuf};

/// Main executable of an .app bundle (Contents/MacOS/<CFBundleExecutable>), or the path itself.
fn resolve_binary(p: &Path) -> Result<PathBuf, String> {
    if !p.is_dir() {
        return if p.is_file() { Ok(p.to_path_buf()) } else { Err(crate::tf!("Nicht gefunden: {}", p.display())) };
    }
    let contents = p.join("Contents");
    let name = plist::Value::from_file(contents.join("Info.plist")).ok()
        .and_then(|v| v.as_dictionary()?.get("CFBundleExecutable")?.as_string().map(String::from))
        .or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()));
    let exe = name.map(|n| contents.join("MacOS").join(n)).filter(|e| e.is_file());
    exe.ok_or_else(|| crate::tf!("In {} wurde kein Mac-Programm gefunden.", p.display()))
}

fn dialog(title: &str, text: &str) {
    if std::env::var_os("MACHDOCK_GUI_SCRIPT").is_some() {
        // scripted test run: nobody can click a box away
        eprintln!("[dialog] {title}: {text}");
        return;
    }
    rfd::MessageDialog::new().set_title(title).set_level(rfd::MessageLevel::Warning).set_description(text).show();
}

/// Returns the process exit code.
pub fn run_cli(args: &[String]) -> i32 {
    let Some(target) = args.first() else {
        dialog("Machdock-Runtime", crate::i18n::tr("Aufruf: machdock --run <App.app oder Programm> [Argumente]"));
        return 2;
    };
    let target = PathBuf::from(target);
    let app_name = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let binary = match resolve_binary(&target) {
        Ok(b) => b,
        Err(e) => { dialog("Machdock-Runtime", &e); return 1; }
    };

    let insp = match crate::macrt::inspect(&binary) {
        Ok(i) => i,
        Err(e) => { dialog("Machdock-Runtime", &crate::tf!("„{}“ ist kein startbares Mac-Programm:\n{}", app_name, format!("{:#}", e))); return 1; }
    };
    if !insp.has_x86_64 || !insp.startable {
        let mut text = crate::tf!("„{}“ kann die Machdock-Runtime noch nicht starten.\n\n", app_name);
        if let Some(r) = &insp.reason { text.push_str(r); text.push_str("\n\n"); }
        if !insp.missing_dylibs.is_empty() {
            text.push_str(crate::i18n::tr("Fehlende macOS-Bibliotheken:\n"));
            for d in insp.missing_dylibs.iter().take(12) {
                let short = d.rsplit('/').next().unwrap_or(d);
                text.push_str(&format!("  • {short}\n"));
            }
            if insp.missing_dylibs.len() > 12 { text.push_str(&crate::tf!("  … und {} weitere\n", insp.missing_dylibs.len() - 12)); }
            text.push('\n');
        }
        text.push_str(&crate::tf!("Architekturen: {}\n\nTipp: In Machdock „Windows-Version suchen“ – viele Apps gibt es auch für Windows.", insp.archs.join(", ")));
        dialog("Machdock-Runtime", &text);
        return 1;
    }

    // Windowed (AppKit) programs get no console window of their own; output still
    // reaches a parent terminal if there is one.
    let gui = crate::macrt::is_gui_binary(&binary);
    let own_console = if gui { attach_parent_console(); false } else { attach_console() };
    let code = match crate::macrt::run(&binary, &args[1..]) {
        Ok(c) => c,
        Err(e) => {
            if own_console { eprintln!("Machdock-Runtime: {e:#}"); } else { dialog("Machdock-Runtime", &format!("{e:#}")); }
            1
        }
    };
    if gui && let Some(msg) = crate::macrt::take_fatal_error() {
        let msg = msg.trim_start_matches("Machdock-Runtime: ");
        dialog(&format!("{app_name} – Machdock-Runtime"), &crate::tf!("„{}“ wurde beendet:\n\n{}", app_name, msg));
    }
    if own_console {
        // launched from a shortcut: keep the window open so the output can be read
        println!("\n[„{app_name}“ beendet mit Code {code}. Enter zum Schließen]");
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
    code
}

/// Attach to the parent's console if there is one (never opens a new window).
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: plain Win32 call without pointers.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Use the parent's console (started from a terminal) or open a new one.
/// Returns true if a new console window was created.
fn attach_console() -> bool {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    // SAFETY: plain Win32 calls without pointers.
    unsafe {
        // output goes to a pipe or file already
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if !h.is_null() && h as isize != -1 { return false; }
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 { return false; }
        AllocConsole() != 0
    }
}
