//! Open-source lookup: finds the app's GitHub repository from links in the bundle and asks
//! the GitHub releases API for an official Windows build. Nothing is downloaded here unless
//! the user clicks the button in the card.

use crate::model::{AppInfo, Progress};
use crate::pybrain::normalize_name;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// An official Windows build attached to a GitHub release.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowsAsset {
    /// "owner/repo".
    pub repo: String,
    pub tag: String,
    pub name: String,
    pub size: u64,
    pub url: String,
    /// The release page.
    pub page: String,
    /// SHA-256 published by GitHub, if any.
    pub sha256: Option<String>,
}

impl WindowsAsset {
    /// Installers can be started directly; archives are opened through the release page.
    pub fn is_installer(&self) -> bool {
        let n = self.name.to_ascii_lowercase();
        n.ends_with(".exe") || n.ends_with(".msi")
    }
}

/// Repositories of frameworks and tools that many apps merely mention.
const GENERIC_OWNERS: &[&str] = &["sparkle-project", "electron", "python", "astral-sh", "nodejs", "apple", "swiftlang", "microsoft", "google", "about", "orgs", "sponsors", "features", "login"];

fn repo_from_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let mut seg = path.split(['/', '?', '#']).filter(|s| !s.is_empty());
    let (owner, repo) = if let Some(o) = host.strip_suffix(".github.io") {
        (o.to_string(), seg.next()?.to_string())
    } else if matches!(host.as_str(), "github.com" | "www.github.com" | "raw.githubusercontent.com") {
        (seg.next()?.to_string(), seg.next()?.to_string())
    } else if host == "api.github.com" && seg.next() == Some("repos") {
        (seg.next()?.to_string(), seg.next()?.to_string())
    } else {
        return None;
    };
    let repo = repo.strip_suffix(".git").unwrap_or(&repo).to_string();
    let ok = |s: &str| !s.is_empty() && s.len() < 100 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (ok(&owner) && ok(&repo)).then_some((owner, repo))
}

/// The app's own repository ("owner/repo"), or `None` if no link clearly belongs to the app.
/// A repo counts only if its name resembles the app's name, so that the repository of a
/// bundled library is never offered as "the Windows version".
pub fn find_repo(app: &AppInfo) -> Option<String> {
    let squash = |s: &str| normalize_name(s).replace('-', "");
    let mut names = vec![squash(&app.name)];
    let mut urls = app.runtimes.urls.clone();
    if let Some(id) = &app.bundle_id {
        let parts: Vec<&str> = id.split('.').collect();
        if let Some(last) = parts.last() {
            names.push(squash(last));
        }
        // io.github.<owner>.<repo> / com.github.<owner>.<repo>
        if parts.len() == 4 && parts[1].eq_ignore_ascii_case("github") {
            urls.push(format!("https://github.com/{}/{}", parts[2], parts[3]));
        }
    }
    names.retain(|n| n.len() >= 3 && !matches!(n.as_str(), "app" | "mac" | "macos" | "desktop"));
    let mut score: HashMap<String, u32> = HashMap::new();
    for (owner, repo) in urls.iter().filter_map(|u| repo_from_url(u)) {
        if GENERIC_OWNERS.contains(&owner.to_ascii_lowercase().as_str()) {
            continue;
        }
        let r = squash(&repo);
        let points = if names.contains(&r) {
            10
        } else if names.iter().any(|n| n.len() >= 4 && r.len() >= 4 && (r.starts_with(n.as_str()) || n.starts_with(&r))) {
            3
        } else {
            continue;
        };
        *score.entry(format!("{owner}/{repo}")).or_default() += points;
    }
    score.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|(r, _)| r)
}

/// How well a release asset fits 64-bit Windows; 0 = not a Windows build.
fn asset_score(name: &str) -> u8 {
    let n = name.to_ascii_lowercase();
    let words: Vec<&str> = n.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let installer = n.ends_with(".exe") || n.ends_with(".msi");
    let win = words.iter().any(|w| matches!(*w, "win" | "win32" | "win64" | "windows" | "winx64"));
    if !(installer || n.ends_with(".zip") && win) || words.iter().any(|w| matches!(*w, "darwin" | "macos" | "mac" | "osx" | "linux")) {
        return 0;
    }
    if words.iter().any(|w| matches!(*w, "arm64" | "aarch64" | "ia32" | "x86" | "i686")) && !n.contains("x86_64") && !n.contains("x64") {
        return 1;
    }
    let x64 = words.iter().any(|w| matches!(*w, "x64" | "amd64" | "win64" | "winx64")) || n.contains("x86_64");
    2 + u8::from(installer) * 4 + u8::from(x64) * 2 + u8::from(win)
}

/// The best Windows asset in a GitHub `/releases` answer (newest stable release first).
fn pick_asset(repo: &str, releases: &serde_json::Value) -> Option<WindowsAsset> {
    let prefix = format!("https://github.com/{repo}/").to_ascii_lowercase();
    releases.as_array()?.iter().filter(|r| r["draft"] != true && r["prerelease"] != true).find_map(|r| {
        let (_, a) = r["assets"]
            .as_array()?
            .iter()
            .filter_map(|a| Some((asset_score(a["name"].as_str()?), a)))
            .filter(|(s, a)| *s > 1 && a["browser_download_url"].as_str().is_some_and(|u| u.to_ascii_lowercase().starts_with(&prefix)))
            .max_by_key(|(s, _)| *s)?;
        Some(WindowsAsset {
            repo: repo.to_string(),
            tag: r["tag_name"].as_str().unwrap_or("").to_string(),
            name: a["name"].as_str()?.to_string(),
            // nothing bigger than 2 GB is an installer
            size: a["size"].as_u64().filter(|s| *s > 0 && *s <= 2 << 30)?,
            url: a["browser_download_url"].as_str()?.to_string(),
            page: r["html_url"].as_str().filter(|u| u.to_ascii_lowercase().starts_with(&prefix)).map(str::to_string).unwrap_or_else(|| format!("https://github.com/{repo}/releases")),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|h| h.len() == 64).map(str::to_ascii_lowercase),
        })
    })
}

/// Asks GitHub for an official Windows build of the app (metadata only).
pub fn lookup(repo: &str) -> Result<Option<WindowsAsset>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().user_agent("Machdock").timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut r = match agent.get(format!("https://api.github.com/repos/{repo}/releases?per_page=10")).call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(ureq::Error::StatusCode(403 | 429)) => bail!("{}", crate::i18n::tr("GitHub lässt gerade keine weiteren Anfragen zu – bitte später noch einmal versuchen.")),
        Err(e) => return Err(e).context(crate::i18n::tr("GitHub ist nicht erreichbar")),
    };
    let text = r.body_mut().with_config().limit(16 << 20).read_to_string().context(crate::i18n::tr("Antwort von GitHub unvollständig"))?;
    Ok(pick_asset(repo, &serde_json::from_str(&text).context(crate::i18n::tr("Unerwartete Antwort von GitHub"))?))
}

/// Downloads the asset into `dir` and checks size and (if GitHub publishes one) SHA-256.
pub fn download(a: &WindowsAsset, dir: &Path, progress: &dyn Fn(Progress)) -> Result<PathBuf> {
    if !a.is_installer() {
        bail!("{}", crate::tf!("Unerwarteter Dateiname: {}", a.name));
    }
    fetch(&a.url, &a.name, a.size, a.sha256.as_deref(), dir, progress)
}

/// Downloads `url` to `dir/name`. The file is kept only if it has `size` bytes and, if given, the SHA-256.
/// A file of an earlier download that still matches is used again.
pub fn fetch(url: &str, name: &str, size: u64, sha256: Option<&str>, dir: &Path, progress: &dyn Fn(Progress)) -> Result<PathBuf> {
    struct A<'a> {
        name: &'a str,
        url: &'a str,
        size: u64,
        sha256: Option<&'a str>,
    }
    let a = A { name, url, size, sha256 };
    if a.name.contains(['/', '\\', ':']) || a.name.starts_with('.') || !a.url.starts_with("https://") {
        bail!("{}", crate::tf!("Unerwarteter Dateiname: {}", a.name));
    }
    std::fs::create_dir_all(dir).context(crate::i18n::tr("Download-Ordner konnte nicht angelegt werden"))?;
    let dest = dir.join(a.name);
    if let (Some(want), Ok(old)) = (a.sha256, std::fs::read(&dest)) {
        if old.len() as u64 == a.size && Sha256::digest(&old).iter().map(|b| format!("{b:02x}")).collect::<String>() == want {
            return Ok(dest);
        }
    }
    let part = dir.join(format!("{}.part", a.name));
    progress(Progress::Status(crate::tf!("{} wird heruntergeladen …", a.name)));
    let agent: ureq::Agent = ureq::Agent::config_builder().user_agent("Machdock").build().into();
    let mut resp = agent.get(a.url).call().with_context(|| crate::tf!("Download fehlgeschlagen: {}", a.url))?;
    let mut reader = resp.body_mut().with_config().limit(a.size + 1).reader();
    let mut out = std::fs::File::create(&part).context(crate::i18n::tr("Datei konnte nicht angelegt werden"))?;
    let (mut h, mut done, mut buf) = (Sha256::new(), 0u64, vec![0u8; 1 << 16]);
    let copied: Result<()> = loop {
        match reader.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                if let Err(e) = out.write_all(&buf[..n]) {
                    break Err(e.into());
                }
                h.update(&buf[..n]);
                done += n as u64;
                progress(Progress::Fraction(done as f32 / a.size.max(1) as f32));
            }
            Err(e) => break Err(e.into()),
        }
    };
    drop(out);
    let hash: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if copied.is_err() || done != a.size || a.sha256.is_some_and(|w| w != hash) {
        let _ = std::fs::remove_file(&part);
        copied.context(crate::i18n::tr("Download abgebrochen"))?;
        bail!("{}", crate::tf!("Größe oder Prüfsumme von {} stimmt nicht – Download verworfen.", a.name));
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}

/// Starts a downloaded installer (Windows shows its usual prompts).
pub fn launch_installer(p: &Path) -> Result<()> {
    let msi = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("msi"));
    let spawned = if msi { std::process::Command::new("msiexec").arg("/i").arg(p).spawn() } else { std::process::Command::new("explorer").arg(p).spawn() };
    spawned.map(|_| ()).with_context(|| crate::tf!("{} konnte nicht gestartet werden", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_urls() {
        let r = |u: &str| repo_from_url(u).map(|(a, b)| format!("{a}/{b}"));
        assert_eq!(r("https://github.com/acme/demo/releases/latest").as_deref(), Some("acme/demo"));
        assert_eq!(r("https://acme.github.io/demo/appcast.xml").as_deref(), Some("acme/demo"));
        assert_eq!(r("https://api.github.com/repos/acme/demo/releases").as_deref(), Some("acme/demo"));
        assert_eq!(r("https://raw.githubusercontent.com/acme/demo/main/a.xml").as_deref(), Some("acme/demo"));
        assert_eq!(r("https://github.com/acme"), None);
        assert_eq!(r("https://example.com/acme/demo"), None);
    }

    #[test]
    fn asset_scores() {
        assert!(asset_score("Demo-Setup-1.0-x64.exe") > asset_score("demo-windows-x64.zip"));
        assert!(asset_score("Demo_1.0_x64_en-US.msi") > 1);
        for n in ["Demo-mac.zip", "Demo.dmg", "darwin-arm64.zip", "demo-linux-x64.zip", "demo.exe.blockmap", "latest.yml"] {
            assert_eq!(asset_score(n), 0, "{n}");
        }
        assert_eq!(asset_score("Demo-win-arm64.exe"), 1);
    }

    #[test]
    fn picks_newest_stable_windows_asset() {
        let asset = |n: &str| serde_json::json!({"name": n, "size": 42, "browser_download_url": format!("https://github.com/acme/demo/releases/download/x/{n}"), "digest": format!("sha256:{}", "a".repeat(64))});
        let j = serde_json::json!([
            {"tag_name": "v3b", "prerelease": true, "assets": [asset("Demo-3-x64.exe")]},
            {"tag_name": "v2", "assets": [asset("Demo-2.dmg")]},
            {"tag_name": "v1", "html_url": "https://github.com/acme/demo/releases/tag/v1", "assets": [asset("Demo-1.dmg"), asset("demo-win-x64.zip"), asset("Demo-1-x64.exe")]},
        ]);
        let a = pick_asset("acme/demo", &j).unwrap();
        assert_eq!((a.tag.as_str(), a.name.as_str(), a.size), ("v1", "Demo-1-x64.exe", 42));
        assert!(a.is_installer() && a.sha256.is_some());
        assert!(pick_asset("other/repo", &j).is_none());
    }
}
