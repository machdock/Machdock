//! winget integration: search for native Windows versions of macOS apps.

use crate::model::WingetPackage;
use anyhow::{Context, Result, anyhow, bail};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_RESULTS: usize = 15;

/// Locates winget.exe (PATH or the WindowsApps execution alias).
fn winget_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join("winget.exe");
            if p.exists() {
                return Some(p);
            }
        }
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let p = PathBuf::from(local).join(r"Microsoft\WindowsApps\winget.exe");
    p.exists().then_some(p)
}

/// Whether winget is installed.
pub fn available() -> bool {
    winget_path().is_some()
}

/// Searches the winget community repository. Returns at most 15 packages.
pub fn search(query: &str) -> Result<Vec<WingetPackage>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let exe = winget_path().ok_or_else(|| {
        anyhow!("{}", crate::i18n::tr("winget ist nicht installiert. Installiere den „App-Installer“ aus dem Microsoft Store."))
    })?;
    let out = Command::new(exe)
        .args(["search", "--query", query, "--source", "winget"])
        .args(["--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context(crate::i18n::tr("winget konnte nicht gestartet werden"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let lines = clean_lines(&text);
    match parse_table(&lines) {
        Some(pkgs) => Ok(pkgs),
        None => {
            if out.status.success() || looks_like_no_result(&lines) {
                Ok(Vec::new())
            } else {
                let msg = lines
                    .iter()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| format!("Exit-Code {:?}", out.status.code()));
                bail!("{}", crate::tf!("winget-Suche fehlgeschlagen: {}", msg))
            }
        }
    }
}

fn looks_like_no_result(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let l = l.to_lowercase();
        l.contains("kein paket") || l.contains("no package") || l.contains("keine paket")
    })
}

/// Removes spinner/progress junk: keeps the text after the last '\r' of each line
/// and drops lines that only consist of spinner or progress-bar characters.
fn clean_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| {
            let l = l.trim_end_matches('\r');
            match l.rfind('\r') {
                Some(i) => &l[i + 1..],
                None => l,
            }
        })
        .filter(|l| {
            let t = l.trim();
            t.is_empty()
                || !t.chars().all(|c| {
                    matches!(c, '-' | '\\' | '|' | '/' | ' ')
                        || ('\u{2580}'..='\u{259F}').contains(&c)
                })
                || is_separator(t)
        })
        .map(|l| l.to_string())
        .collect()
}

fn is_separator(t: &str) -> bool {
    t.len() >= 10 && t.chars().all(|c| c == '-')
}

/// Approximate terminal display width of a char (wide East-Asian chars and emoji = 2).
fn char_width(c: char) -> usize {
    let u = c as u32;
    let wide = matches!(u,
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF |
        0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F |
        0x1F900..=0x1F9FF | 0x20000..=0x3FFFD);
    if wide { 2 } else { 1 }
}

/// Slices a line by display columns [start, end).
fn slice_cols(line: &str, start: usize, end: Option<usize>) -> String {
    let mut col = 0;
    let mut out = String::new();
    for c in line.chars() {
        let w = char_width(c);
        if col >= start && end.is_none_or(|e| col < e) {
            out.push(c);
        }
        col += w;
        if end.is_some_and(|e| col >= e) {
            break;
        }
    }
    out.trim().to_string()
}

/// Parses winget's table output. Header labels are localised, so column starts are
/// derived from where each header word begins. `None` if no table was found.
fn parse_table(lines: &[String]) -> Option<Vec<WingetPackage>> {
    let sep = lines.iter().position(|l| is_separator(l.trim()))?;
    let header = lines[..sep].iter().rev().find(|l| !l.trim().is_empty())?;

    let mut starts = Vec::new();
    let mut col = 0;
    let mut prev_space = true;
    for c in header.chars() {
        let space = c == ' ';
        if !space && prev_space {
            starts.push(col);
        }
        prev_space = space;
        col += char_width(c);
    }
    if starts.len() < 3 {
        return None;
    }

    let mut pkgs = Vec::new();
    for line in &lines[sep + 1..] {
        if line.trim().is_empty() {
            if pkgs.is_empty() {
                continue;
            }
            break;
        }
        let name = slice_cols(line, starts[0], Some(starts[1]));
        let id = slice_cols(line, starts[1], Some(starts[2]));
        let version = slice_cols(line, starts[2], starts.get(3).copied());
        if name.is_empty() || id.is_empty() || id.contains(' ') {
            continue;
        }
        pkgs.push(WingetPackage { name, id, version });
        if pkgs.len() >= MAX_RESULTS {
            break;
        }
    }
    Some(pkgs)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// Opens a visible console running `winget install` so the user sees progress
/// and accepts license agreements themselves.
pub fn install_interactive(id: &str) -> Result<()> {
    install_from(id, false)
}

/// The same from the winget community source or, with `store`, from the Microsoft Store.
pub fn install_from(id: &str, store: bool) -> Result<()> {
    if !valid_id(id) {
        bail!("{}", crate::tf!("Ungültige Paket-ID: {}", id));
    }
    if !available() {
        bail!("{}", crate::i18n::tr("winget ist nicht installiert. Installiere den „App-Installer“ aus dem Microsoft Store."));
    }
    Command::new("cmd")
        .args(["/c", "start", "Machdock – winget", "cmd", "/k"])
        .args(["winget", "install", "--id", id, "-e", "--source", if store { "msstore" } else { "winget" }])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context(crate::i18n::tr("Konsole für winget konnte nicht geöffnet werden"))?;
    Ok(())
}

/// Web search URL for "<name> Windows download".
pub fn web_search_url(app_name: &str) -> String {
    let q = format!("{} Windows download", app_name.trim());
    let mut enc = String::new();
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                enc.push(b as char)
            }
            b' ' => enc.push('+'),
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://duckduckgo.com/?q={enc}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_german_table() {
        let text = "   - \r   \\ \r\nName              ID               Version  Übereinstimmung  Quelle\r\n\
            ------------------------------------------------------------------\r\n\
            Discord           Discord.Discord  1.0.9274 ProductCode: x  winget\r\n\
            日本語アプリ      Foo.Bar          2.0               winget\r\n";
        let lines = clean_lines(text);
        let p = parse_table(&lines).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].id, "Discord.Discord");
        assert_eq!(p[0].version, "1.0.9274");
        assert_eq!(p[1].id, "Foo.Bar");
    }

    #[test]
    #[ignore]
    fn live_search() {
        for q in ["Discord", "Obsidian", "Spotify", "zzzzqqqxnotfound"] {
            let r = search(q).unwrap();
            println!("{q}: {r:?}");
        }
    }
}
