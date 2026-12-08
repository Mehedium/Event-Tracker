//! In-app updates from the public GitHub repo's releases.
//!
//! Check: `GET /repos/{owner}/{repo}/releases/latest`, anonymously (a `GITHUB_TOKEN` in the
//! environment is used if present, only to lift the rate limit on dev machines). When the API's
//! hourly limit is used up, the release web pages stand in (`web_latest`). Install: download the release's
//! `PMCET-Single-win64.exe` through the API asset URL, check its SHA-256 (GitHub's `digest`,
//! or `SHA256SUMS.txt`), back up the database, then swap the exe: Windows lets a running exe
//! be renamed, so the old one becomes `<name>.old.exe` and the new one takes its name.
//! The new copy is started with `--after=<pid>`, waits for this process to exit, and deletes
//! the old exe. Nothing but the exe file is ever touched; tracker.db and backups/ stay put.
//!
//! Same behaviour as the Tauri build's updater; it runs on a background thread with a
//! blocking HTTP client instead of an async one.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const ASSET_EXE: &str = "PMCET-Single-win64.exe";
pub const ASSET_SUMS: &str = "SHA256SUMS.txt";
const AFTER_FLAG: &str = "--after=";
const UA: &str = concat!("PMCET-Event-Tracker/", env!("CARGO_PKG_VERSION"));

pub fn repo() -> &'static str {
    env!("PMCET_REPO_SLUG")
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Tokens to try, best first: an environment token (dev machines, CI), then none.
fn candidates() -> Vec<Option<String>> {
    let mut v = vec![];
    for k in ["PMCET_GITHUB_TOKEN", "GITHUB_TOKEN", "GH_TOKEN"] {
        if let Some(t) = std::env::var(k).ok().filter(|s| !s.trim().is_empty()) {
            v.push(Some(t.trim().into()));
        }
    }
    v.push(None);
    v
}

#[derive(Deserialize, Clone, Debug)]
struct GhAsset {
    name: String,
    url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    UpToDate,
    Available,
    NeedsAuth,
    NoReleases,
    Error,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub status: Status,
    pub current: String,
    pub latest: Option<String>,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub url: Option<String>,
    pub message: Option<String>,
    /// False when the exe's folder is read-only, so it can't replace itself.
    pub can_install: bool,
}

#[derive(Default)]
pub struct Updater {
    found: Mutex<Option<(GhRelease, Option<String>)>>,
    busy: Mutex<bool>,
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(10))
        .timeout(None)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

fn api_get(c: &reqwest::blocking::Client, url: &str, token: Option<&str>) -> reqwest::blocking::RequestBuilder {
    let mut r = c
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(20));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    r
}

pub fn newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.parse().unwrap_or(0)).collect()
    }
    let (mut a, mut b) = (parts(latest), parts(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

impl Updater {
    fn accept(&self, out: &mut Check, rel: GhRelease, token: Option<String>) {
        let latest = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
        out.status = if newer(&latest, current_version()) { Status::Available } else { Status::UpToDate };
        out.latest = Some(latest);
        out.notes = rel.body.clone().filter(|b| !b.trim().is_empty());
        out.published_at = rel.published_at.clone();
        out.url = Some(rel.html_url.clone());
        *self.found.lock().unwrap() = Some((rel, token));
    }

    pub fn check(&self, can_install: bool) -> Check {
        let mut out = Check {
            status: Status::Error,
            current: current_version().into(),
            latest: None,
            notes: None,
            published_at: None,
            url: None,
            message: None,
            can_install,
        };
        let c = match client() {
            Ok(c) => c,
            Err(e) => {
                out.message = Some(e);
                return out;
            }
        };
        let latest_url = format!("https://api.github.com/repos/{}/releases/latest", repo());
        for token in candidates() {
            let resp = match api_get(&c, &latest_url, token.as_deref()).send() {
                Ok(r) => r,
                Err(e) => {
                    out.message = Some(if e.is_connect() || e.is_timeout() { "Can't reach GitHub. Check the internet connection.".into() } else { e.to_string() });
                    return out;
                }
            };
            let code = resp.status().as_u16();
            let limited = resp.headers().get("x-ratelimit-remaining").and_then(|v| v.to_str().ok()) == Some("0");
            match code {
                200 => {
                    let rel: GhRelease = match resp.json() {
                        Ok(r) => r,
                        Err(e) => {
                            out.message = Some(format!("Unexpected answer from GitHub: {e}"));
                            return out;
                        }
                    };
                    self.accept(&mut out, rel, token);
                    return out;
                }
                404 if token.is_some() => {
                    // Either no published release yet, or this token can't see the repo.
                    let repo_url = format!("https://api.github.com/repos/{}", repo());
                    if let Ok(r) = api_get(&c, &repo_url, token.as_deref()).send() {
                        if r.status().is_success() {
                            out.status = Status::NoReleases;
                            return out;
                        }
                    }
                }
                403 | 429 if limited || code == 429 => {
                    // The API allows 60 anonymous calls an hour per internet connection, shared
                    // with everything else on it. The release web pages don't count against that.
                    match web_latest(&c) {
                        Ok(rel) => self.accept(&mut out, rel, None),
                        Err(_) => out.message = Some("GitHub's rate limit was reached. Try again in an hour.".into()),
                    }
                    return out;
                }
                401 | 403 | 404 => {}
                _ => {
                    out.message = Some(format!("GitHub answered {code}."));
                    return out;
                }
            }
        }
        out.status = Status::NeedsAuth;
        out
    }

    /// Downloads, verifies and swaps in the new exe. On success the caller exits the app.
    pub fn install(
        &self,
        paths: &crate::paths::Paths,
        before_swap: impl FnOnce() -> Result<PathBuf, String>,
        progress: impl Fn(u64, u64),
    ) -> Result<String, String> {
        {
            let mut busy = self.busy.lock().unwrap();
            if *busy {
                return Err("An update is already being installed.".into());
            }
            *busy = true;
        }
        let res = self.install_inner(paths, before_swap, progress);
        *self.busy.lock().unwrap() = false;
        res
    }

    fn install_inner(
        &self,
        paths: &crate::paths::Paths,
        before_swap: impl FnOnce() -> Result<PathBuf, String>,
        progress: impl Fn(u64, u64),
    ) -> Result<String, String> {
        if !paths.exe_dir_writable() {
            return Err(format!("The app's folder can't be written to ({}). Move the app to a folder you own.", paths.exe_dir.display()));
        }
        let (rel, token) = self.found.lock().unwrap().clone().ok_or("Check for updates first.")?;
        let version = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
        let asset = rel.assets.iter().find(|a| a.name == ASSET_EXE).ok_or_else(|| format!("Release {} has no {ASSET_EXE}.", rel.tag_name))?;
        let c = client()?;

        let expected = match asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
            Some(h) => h.to_ascii_lowercase(),
            None => {
                let sums = rel.assets.iter().find(|a| a.name == ASSET_SUMS).ok_or("The release has no checksum, so it can't be verified.")?;
                let text = String::from_utf8_lossy(&download_all(&c, &sums.url, token.as_deref())?).into_owned();
                text.lines()
                    .find_map(|l| {
                        let mut it = l.split_whitespace();
                        let hash = it.next()?;
                        let name = it.next()?.trim_start_matches('*');
                        (name == ASSET_EXE).then(|| hash.to_ascii_lowercase())
                    })
                    .ok_or("The release's checksum list doesn't include the app.")?
            }
        };

        let stem = paths.exe.file_stem().and_then(|s| s.to_str()).unwrap_or("PMCET").to_string();
        let new_path = paths.exe_dir.join(format!("{stem}.new.exe"));
        let old_path = paths.exe_dir.join(format!("{stem}.old.exe"));
        let _ = std::fs::remove_file(&new_path);

        // Download straight to disk, hashing as it arrives.
        let mut resp = follow(&c, &asset.url, token.as_deref())?;
        let total = resp.content_length().unwrap_or(asset.size);
        let mut file = std::fs::File::create(&new_path).map_err(|e| format!("Can't write the download: {e}"))?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let mut last = Instant::now();
        let mut first = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = resp.read(&mut buf).map_err(|e| format!("Download interrupted: {e}"))?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            if first.len() < 2 {
                let take = (2 - first.len()).min(chunk.len());
                first.extend_from_slice(&chunk[..take]);
            }
            hasher.update(chunk);
            file.write_all(chunk).map_err(|e| format!("Can't write the download: {e}"))?;
            received += n as u64;
            if last.elapsed() >= Duration::from_millis(120) {
                progress(received, total);
                last = Instant::now();
            }
        }
        progress(received, total);
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);

        let actual = format!("{:x}", hasher.finalize());
        if actual != expected || !first.starts_with(b"MZ") {
            let _ = std::fs::remove_file(&new_path);
            return Err("The download didn't match its checksum, so it wasn't installed.".into());
        }

        // Data first: flush and back up the database; no write can land after this.
        let backup = before_swap()?;

        let _ = std::fs::remove_file(&old_path);
        std::fs::rename(&paths.exe, &old_path).map_err(|e| format!("Couldn't move the running app aside: {e}"))?;
        if let Err(e) = std::fs::rename(&new_path, &paths.exe) {
            let _ = std::fs::rename(&old_path, &paths.exe);
            return Err(format!("Couldn't put the new version in place: {e}"));
        }

        let marker = serde_json::json!({
            "from": current_version(), "to": version, "backup": backup.display().to_string(),
            "updated_at": crate::db::now(),
        });
        let _ = std::fs::write(paths.marker(), marker.to_string());

        if let Err(e) = std::process::Command::new(&paths.exe).arg(format!("{AFTER_FLAG}{}", std::process::id())).current_dir(&paths.exe_dir).spawn() {
            // Put the old exe back so the next start runs a known-good copy.
            let _ = std::fs::rename(&paths.exe, &new_path);
            let _ = std::fs::rename(&old_path, &paths.exe);
            let _ = std::fs::remove_file(paths.marker());
            return Err(format!("Couldn't start the new version: {e}"));
        }
        Ok(version)
    }
}

/// GET through GitHub's redirects. The API asset URL answers 302 to a signed storage URL,
/// which must be fetched *without* the Authorization header (it rejects one).
fn follow(c: &reqwest::blocking::Client, url: &str, token: Option<&str>) -> Result<reqwest::blocking::Response, String> {
    let mut url = url.to_string();
    let mut auth = token;
    for _ in 0..5 {
        let mut r = c.get(&url).header("Accept", "application/octet-stream");
        if let Some(t) = auth {
            r = r.bearer_auth(t).header("X-GitHub-Api-Version", "2022-11-28");
        }
        let resp = r.send().map_err(|e| format!("Download failed: {e}"))?;
        if resp.status().is_redirection() {
            let next = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("Download failed: bad redirect.")?.to_string();
            let same_host = reqwest::Url::parse(&next).ok().and_then(|u| u.host_str().map(|h| h == "api.github.com")).unwrap_or(false);
            if !same_host {
                auth = None;
            }
            url = next;
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("Download failed: GitHub answered {}.", resp.status().as_u16()));
        }
        return Ok(resp);
    }
    Err("Download failed: too many redirects.".into())
}

/// The latest release without the API: `github.com/<repo>/releases/latest` redirects to the
/// release's tag page, and the files download from fixed web addresses. No notes or sizes;
/// the exe is still checked against SHA256SUMS.txt.
fn web_latest(c: &reqwest::blocking::Client) -> Result<GhRelease, String> {
    let base = format!("https://github.com/{}/releases", repo());
    let resp = c.get(format!("{base}/latest")).timeout(Duration::from_secs(20)).send().map_err(|e| e.to_string())?;
    let loc = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("No release found.")?;
    let tag = tag_from_location(loc).ok_or("No release found.")?;
    let asset = |name: &str| GhAsset { name: name.into(), url: format!("{base}/download/{tag}/{name}"), size: 0, digest: None };
    Ok(GhRelease { html_url: format!("{base}/tag/{tag}"), assets: vec![asset(ASSET_EXE), asset(ASSET_SUMS)], tag_name: tag, body: None, published_at: None })
}

/// `…/releases/tag/v2.2.0` → `v2.2.0`.
fn tag_from_location(loc: &str) -> Option<String> {
    let tag = loc.split("/releases/tag/").nth(1)?.split(['?', '#']).next()?;
    (!tag.is_empty() && !tag.contains('/')).then(|| tag.to_string())
}

fn download_all(c: &reqwest::blocking::Client, url: &str, token: Option<&str>) -> Result<Vec<u8>, String> {
    let resp = follow(c, url, token)?;
    resp.bytes().map(|b| b.to_vec()).map_err(|e| format!("Download failed: {e}"))
}

/// Started by an update as `--after=<pid>`: wait (up to 20 s) for the old copy to exit
/// before opening the database or claiming the single-instance lock.
pub fn wait_for_predecessor() {
    let Some(pid) = std::env::args().find_map(|a| a.strip_prefix(AFTER_FLAG).and_then(|p| p.parse::<u32>().ok())) else { return };
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        // SAFETY: plain Win32 calls; the handle is closed after the wait.
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                WaitForSingleObject(h, 20_000);
                CloseHandle(h);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}

/// Removes the previous exe and any unfinished download left beside this one.
pub fn cleanup_leftovers(exe: &Path) {
    let Some(dir) = exe.parent() else { return };
    let stem = exe.file_stem().and_then(|s| s.to_str()).unwrap_or("PMCET").to_string();
    let files = [dir.join(format!("{stem}.old.exe")), dir.join(format!("{stem}.new.exe"))];
    std::thread::spawn(move || {
        for _ in 0..20 {
            let mut left = false;
            for f in &files {
                if f.exists() && std::fs::remove_file(f).is_err() {
                    left = true;
                }
            }
            if !left {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// The note an update (this app's or the Python version's) leaves for the next start.
pub fn take_marker(paths: &crate::paths::Paths) -> Option<serde_json::Value> {
    for p in [paths.marker(), paths.exe_dir.join(crate::paths::MARKER_FILE)] {
        if let Ok(text) = std::fs::read_to_string(&p) {
            let _ = std::fs::remove_file(&p);
            if let Ok(v) = serde_json::from_str(text.trim_start_matches('\u{feff}')) {
                return Some(v);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(newer("2.0.0", "1.0.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("1.0", "1.0.0"));
        assert!(newer("2.0.1-beta", "2.0.0"));
        assert_eq!(tag_from_location("https://github.com/o/r/releases/tag/v2.2.0").as_deref(), Some("v2.2.0"));
        assert_eq!(tag_from_location("https://github.com/o/r/releases"), None);
    }

    #[test]
    fn asset_names_are_the_release_contract() {
        assert_eq!(ASSET_EXE, "PMCET-Single-win64.exe");
        assert_eq!(ASSET_SUMS, "SHA256SUMS.txt");
    }

    /// Network: the API-free path finds the latest release and its exe matches SHA256SUMS.txt.
    /// `cargo test -- --ignored web_fallback`
    #[test]
    #[ignore]
    fn web_fallback_finds_and_verifies_latest() {
        let c = client().unwrap();
        let rel = web_latest(&c).unwrap();
        assert!(rel.tag_name.starts_with('v'), "{}", rel.tag_name);
        let url = |n: &str| rel.assets.iter().find(|a| a.name == n).unwrap().url.clone();
        let sums = String::from_utf8(download_all(&c, &url(ASSET_SUMS), None).unwrap()).unwrap();
        let want = sums.lines().find_map(|l| l.strip_suffix(&format!("  {ASSET_EXE}"))).unwrap().to_string();
        let exe = download_all(&c, &url(ASSET_EXE), None).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&exe)), want);
        // The whole check answers, rate limit or not.
        let chk = Updater::default().check(true);
        assert!(matches!(chk.status, Status::UpToDate | Status::Available), "{:?} {:?}", chk.status, chk.message);
    }
}
