//! Machdock updates itself from the releases of its GitHub repository: it asks for the latest release, and if
//! that is newer, downloads `Machdock.exe` from it, checks size and SHA-256 against what GitHub states for the
//! file, and swaps it in for the running program. Nothing about the PC or the user is sent; the request is
//! the same any browser makes for the release page.

use crate::model::Progress;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// Where releases are published.
pub const REPO: &str = "machdock/Machdock";
/// The program file in a release.
const ASSET: &str = "Machdock.exe";
/// No release is this big; a bigger file is not taken.
const MAX_SIZE: u64 = 400 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// The release page, for reading what is new.
    pub page: String,
}

/// `2.1.0` from `v2.1.0`; `None` for anything that is not three numbers.
fn parse_version(s: &str) -> Option<[u64; 3]> {
    let mut it = s.trim().trim_start_matches(['v', 'V']).split('.');
    let v = [it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?];
    it.next().is_none().then_some(v)
}

/// The update in GitHub's answer for the latest release, if it is newer than `current` and complete.
fn newer(json: &str, current: &str, repo: &str) -> Result<Option<Update>> {
    let v: serde_json::Value = serde_json::from_str(json).context(crate::i18n::tr("Antwort von GitHub nicht lesbar"))?;
    if v["draft"] == true || v["prerelease"] == true {
        return Ok(None);
    }
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let (Some(new), Some(cur)) = (parse_version(tag), parse_version(current)) else { return Ok(None) };
    if new <= cur {
        return Ok(None);
    }
    let Some(a) = v["assets"].as_array().and_then(|l| l.iter().find(|a| a["name"] == ASSET)) else { return Ok(None) };
    let url = a["browser_download_url"].as_str().unwrap_or_default();
    let size = a["size"].as_u64().unwrap_or(0);
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_ascii_lowercase();
    // only this repository's own release files, of a sane size, with a checksum
    let home = format!("https://github.com/{repo}/releases/download/");
    if !url.starts_with(&home) || size == 0 || size > MAX_SIZE || sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("{}", crate::tf!("Die Veröffentlichung {} ist unvollständig.", tag));
    }
    let version = format!("{}.{}.{}", new[0], new[1], new[2]);
    Ok(Some(Update { page: format!("https://github.com/{repo}/releases/tag/{tag}"), version, url: url.into(), size, sha256 }))
}

/// Asks GitHub for a newer version than the running one.
pub fn check() -> Result<Option<Update>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().user_agent("Machdock").timeout_global(Some(std::time::Duration::from_secs(15))).build().into();
    let mut resp = match agent.get(format!("https://api.github.com/repos/{REPO}/releases/latest")).header("Accept", "application/vnd.github+json").call() {
        Ok(r) => r,
        // no release yet
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e).context(crate::i18n::tr("GitHub ist nicht erreichbar")),
    };
    let text = resp.body_mut().with_config().limit(4 << 20).read_to_string().context(crate::i18n::tr("Antwort von GitHub nicht lesbar"))?;
    newer(&text, env!("CARGO_PKG_VERSION"), REPO)
}

/// Puts `new` in the place of the program file `exe`, which may be running: the old file is moved aside
/// (Windows allows that for a running program) and removed at the next start.
fn swap(exe: &Path, new: &Path) -> Result<()> {
    let old = exe.with_extension("old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).context(crate::i18n::tr("Die laufende Programmdatei ließ sich nicht beiseitelegen"))?;
    if let Err(e) = std::fs::rename(new, exe).or_else(|_| std::fs::copy(new, exe).map(|_| ())) {
        // back to how it was
        let _ = std::fs::rename(&old, exe);
        return Err(e).context(crate::i18n::tr("Die neue Programmdatei ließ sich nicht einsetzen"));
    }
    let _ = std::fs::remove_file(new);
    Ok(())
}

/// Downloads the update, checks it and puts it in place. Returns the program to start again.
pub fn install(u: &Update, progress: &dyn Fn(Progress)) -> Result<PathBuf> {
    let exe = std::env::current_exe().context(crate::i18n::tr("Eigener Programmpfad unbekannt"))?;
    let dir = crate::install::cache_dir().join("update");
    let new = crate::oss::fetch(&u.url, "Machdock-neu.exe", u.size, Some(&u.sha256), &dir, progress)?;
    swap(&exe, &new)?;
    Ok(exe)
}

/// Removes what an earlier update left beside the program.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "30ff51c5fc54ce98946dda398ab32ef5ac7384a2eeb38d797ff934e071cf17f5";

    fn release(tag: &str, url: &str, size: u64, digest: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"assets":[{{"name":"notes.txt","size":3}},{{"name":"Machdock.exe","size":{size},"digest":"{digest}","browser_download_url":"{url}"}}]}}"#)
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(parse_version("v2.10.0"), Some([2, 10, 0]));
        assert!(parse_version("2.10.0") > parse_version("2.9.9"));
        assert_eq!(parse_version("2.1"), None);
        assert_eq!(parse_version("2.1.0.1"), None);
        assert_eq!(parse_version("latest"), None);
    }

    #[test]
    fn only_a_newer_and_complete_release_is_an_update() {
        let url = "https://github.com/a/b/releases/download/v2.1.0/Machdock.exe";
        let got = newer(&release("v2.1.0", url, 1000, &format!("sha256:{SHA}")), "2.0.0", "a/b").unwrap().unwrap();
        assert_eq!(got, Update { version: "2.1.0".into(), url: url.into(), size: 1000, sha256: SHA.into(), page: "https://github.com/a/b/releases/tag/v2.1.0".into() });
        // the same or an older version is none
        assert_eq!(newer(&release("v2.0.0", url, 1000, &format!("sha256:{SHA}")), "2.0.0", "a/b").unwrap(), None);
        assert_eq!(newer(&release("v1.9.9", url, 1000, &format!("sha256:{SHA}")), "2.0.0", "a/b").unwrap(), None);
        // a file from elsewhere, without checksum or of absurd size is refused
        assert!(newer(&release("v2.1.0", "https://example.org/Machdock.exe", 1000, &format!("sha256:{SHA}")), "2.0.0", "a/b").is_err());
        assert!(newer(&release("v2.1.0", "https://github.com/x/y/releases/download/v2.1.0/Machdock.exe", 1000, &format!("sha256:{SHA}")), "2.0.0", "a/b").is_err());
        assert!(newer(&release("v2.1.0", url, 1000, ""), "2.0.0", "a/b").is_err());
        assert!(newer(&release("v2.1.0", url, MAX_SIZE + 1, &format!("sha256:{SHA}")), "2.0.0", "a/b").is_err());
        // drafts and releases without the program are none
        assert_eq!(newer(r#"{"tag_name":"v9.0.0","draft":true,"assets":[]}"#, "2.0.0", "a/b").unwrap(), None);
        assert_eq!(newer(r#"{"tag_name":"v9.0.0","assets":[]}"#, "2.0.0", "a/b").unwrap(), None);
        assert!(newer("<html>", "2.0.0", "a/b").is_err());
    }

    #[test]
    fn new_program_takes_the_place_of_the_old() {
        let dir = std::env::temp_dir().join(format!("machdock-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("Machdock.exe"), dir.join("neu.exe"));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("Machdock.old.exe")).unwrap(), b"old");
        assert!(!new.exists());
        // without a new file everything stays as it was
        assert!(swap(&exe, &new).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
