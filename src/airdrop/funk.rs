//! The radio link to Apple devices. Windows has no AWDL driver and loads only signed ones, so Machdock does not
//! bring its own: it carries the installer of nekodrop (GPL-2.0, github.com/zheznanohana/nekodrop, unchanged,
//! `assets/nekodrop`), whose signed driver and user-mode radio provide the interface `awdl0`. Machdock's own
//! AirDrop engine then uses that interface.
//!
//! Nothing here runs without the user's switch: switching on unpacks the installer, checks its SHA-256 and
//! runs it without its windows (Windows asks for administrator rights); switching off runs nekodrop's own
//! uninstaller the same way.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const VERSION: &str = "3.5.8";
pub const FILE: &str = "nekodrop-3.5.8-setup.exe";
pub const SIZE: u64 = 21_844_656;
pub const SHA256: &str = "30ff51c5fc54ce98946dda398ab32ef5ac7384a2eeb38d797ff934e071cf17f5";
/// The installer as released (Inno Setup).
static INSTALLER: &[u8] = include_bytes!("../../assets/nekodrop/nekodrop-3.5.8-setup.exe");
/// Inno Setup: no wizard, no questions, no restart on its own.
const QUIET: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART";
/// For installing: no Start menu entries either; Machdock is the only way in.
const HIDDEN: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOICONS";

/// Returns `true` if nekodrop's Windows service is registered on this PC.
pub fn installed() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("sc.exe")
        .args(["query", "NekoDropService"])
        .creation_flags(0x0800_0000) // no console window
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Checks size and SHA-256 of a downloaded installer.
pub fn verify(path: &Path, size: u64, sha256: &str) -> Result<(), String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    if len != size {
        return Err(crate::tf!("Die Datei hat {} statt {} Bytes.", len, size));
    }
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    if hex(&h.finalize()) != sha256 {
        return Err(crate::i18n::tr("Die Prüfsumme stimmt nicht. Die Datei wurde nicht gestartet.").into());
    }
    Ok(())
}

/// Writes the installer Machdock carries into `dir` and checks it. A copy that is already there and passes
/// the check is used as it is.
pub fn unpack(dir: &Path) -> Result<PathBuf, String> {
    unpack_from(INSTALLER, FILE, SIZE, SHA256, dir)
}

fn unpack_from(data: &[u8], file: &str, size: u64, sha256: &str, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dest = dir.join(file);
    if dest.exists() && verify(&dest, size, sha256).is_ok() {
        return Ok(dest);
    }
    std::fs::write(&dest, data).map_err(|e| e.to_string())?;
    if let Err(e) = verify(&dest, size, sha256) {
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }
    Ok(dest)
}

/// Runs a program with `args` and waits for it. Windows asks for administrator rights if the program
/// needs them. Returns its exit code.
fn run_and_wait(program: &Path, args: &str) -> Result<u32, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, params) = (wide("open".as_ref()), wide(program.as_os_str()), wide(args.as_ref()));
    // SAFETY: the strings are null-terminated and live through the call; the handle is closed below.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = 1;
        if ShellExecuteExW(&mut info) == 0 {
            return Err(if GetLastError() == 1223 { crate::i18n::tr("Abgebrochen: Windows hat keine Administratorrechte bekommen.").into() } else { crate::tf!("{} ließ sich nicht starten.", program.display()) });
        }
        if info.hProcess.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// Switches the radio on: installs the nekodrop Machdock carries, without its wizard.
pub fn install(dir: &Path) -> Result<(), String> {
    let setup = unpack(dir)?;
    // from the check until the installer has run nobody else may write the file
    use std::os::windows::fs::OpenOptionsExt;
    let _held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&setup).map_err(|e| e.to_string())?;
    verify(&setup, SIZE, SHA256)?;
    match run_and_wait(&setup, HIDDEN)? {
        0 => {
            hide();
            Ok(())
        }
        code => Err(crate::tf!("Das Installationsprogramm von nekodrop endete mit Fehler {}.", code)),
    }
}

/// Keeps nekodrop out of sight: its own window is asked to close and does not start with Windows. Its
/// service stays; Machdock talks to that directly (`funklink`).
pub fn hide() {
    use std::os::windows::process::CommandExt;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    if let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_SET_VALUE) {
        let _ = run.delete_value("nekodrop");
    }
    // the installer may have opened the window; only that program, by name, and without force
    let _ = std::process::Command::new("taskkill.exe").args(["/IM", "nekodrop.exe"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

/// The program path in an uninstall entry such as `"C:\Program Files\nekodrop\unins000.exe" /SILENT`,
/// if it is an Inno Setup uninstaller.
fn uninstaller_in(command: &str) -> Option<PathBuf> {
    let c = command.trim();
    let path = match c.strip_prefix('"') {
        Some(rest) => &rest[..rest.find('"')?],
        None => c,
    };
    let p = PathBuf::from(path);
    let name = p.file_name()?.to_str()?.to_ascii_lowercase();
    (p.is_absolute() && name.starts_with("unins") && name.ends_with(".exe")).then_some(p)
}

/// nekodrop's own uninstaller, from the list of installed programs.
fn uninstaller() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    // only the list every program needs administrator rights to write
    for (root, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        let Ok(list) = RegKey::predef(root).open_subkey_with_flags(LIST, KEY_READ | view) else { continue };
        for key in list.enum_keys().flatten() {
            let Ok(k) = list.open_subkey_with_flags(&key, KEY_READ | view) else { continue };
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            if !name.to_ascii_lowercase().starts_with("nekodrop") {
                continue;
            }
            let found = k.get_value::<String, _>("UninstallString").ok().and_then(|c| uninstaller_in(&c)).filter(|p| p.exists());
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Switches the radio off: runs nekodrop's uninstaller, which gives the Wi-Fi adapter back to Windows.
pub fn remove() -> Result<(), String> {
    let Some(un) = uninstaller() else {
        return Err(crate::i18n::tr("Das Deinstallationsprogramm von nekodrop wurde nicht gefunden. Entferne nekodrop in den Windows-Einstellungen unter „Apps“.").into());
    };
    match run_and_wait(&un, QUIET)? {
        0 => Ok(()),
        code => Err(crate::tf!("Das Deinstallationsprogramm von nekodrop endete mit Fehler {}.", code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn funk_installer_is_checked_before_use() {
        let dir = std::env::temp_dir().join(format!("machdock-funk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("setup.exe");
        std::fs::write(&f, b"hello").unwrap();
        let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(verify(&f, 5, good).is_ok());
        assert!(verify(&f, 6, good).is_err());
        assert!(verify(&f, 5, &good.replace('2', "3")).is_err());
        // a copy that is already there and right is used as it is
        assert_eq!(unpack_from(b"other", "setup.exe", 5, good, &dir).unwrap(), f);
        // a wrong copy is replaced by what Machdock carries, and that is checked too
        std::fs::write(&f, b"hellp").unwrap();
        assert_eq!(unpack_from(b"hello", "setup.exe", 5, good, &dir).unwrap(), f);
        assert_eq!(std::fs::read(&f).unwrap(), b"hello");
        std::fs::remove_file(&f).unwrap();
        assert!(unpack_from(b"hellp", "setup.exe", 5, good, &dir).is_err() && !f.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn funk_installer_in_machdock_is_the_release() {
        assert_eq!(INSTALLER.len() as u64, SIZE);
        assert_eq!(hex(&Sha256::digest(INSTALLER)), SHA256);
    }

    #[test]
    fn funk_uninstaller_is_read_from_its_entry() {
        let p = PathBuf::from(r"C:\Program Files\nekodrop\unins000.exe");
        assert_eq!(uninstaller_in(r#""C:\Program Files\nekodrop\unins000.exe" /SILENT"#), Some(p.clone()));
        assert_eq!(uninstaller_in(r"C:\Program Files\nekodrop\unins000.exe"), Some(p));
        assert_eq!(uninstaller_in(r#""C:\Windows\System32\cmd.exe" /c del"#), None);
        assert_eq!(uninstaller_in("unins000.exe"), None);
    }
}
