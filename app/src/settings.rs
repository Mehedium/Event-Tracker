//! Small per-user settings: theme, "check at startup" and the window's size/position.
//!
//! They live where the Tauri build kept its own: `%APPDATA%\com.pmcomputers.eventtracker`.
//! The window state is read and written in tauri-plugin-window-state's `.window-state.json`
//! format, so the size and position carry over (and stay in step if anyone goes back to v2).
//! The Tauri build kept theme and "check at startup" in WebView2's localStorage; on the first
//! start without `settings.json` those two values are recovered from that store.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const APP_ID: &str = "com.pmcomputers.eventtracker";
const SETTINGS_FILE: &str = "settings.json";
const WINDOW_FILE: &str = ".window-state.json";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub check_at_startup: bool,
    /// Shown in the window title and the top bar; blank shows only "Event Tracker".
    pub business_name: String,
    pub portal: PortalSettings,
    /// Price list shows the tile grid instead of the list.
    pub price_grid: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Theme::Light, check_at_startup: true, business_name: String::new(), portal: PortalSettings::default(), price_grid: false }
    }
}

impl Settings {
    pub fn business(&self) -> Option<&str> {
        Some(self.business_name.trim()).filter(|s| !s.is_empty())
    }

    /// "<business> Event Tracker", or "Event Tracker".
    pub fn window_title(&self) -> String {
        match self.business() {
            Some(b) => format!("{b} Event Tracker"),
            None => "Event Tracker".into(),
        }
    }
}

/// The optional Firestore portal. Nothing project-specific is compiled in: every value is
/// typed once in Settings. The sign-in itself lives in Windows Credential Manager.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PortalSettings {
    /// The hidden section in Settings has been revealed.
    pub unlocked: bool,
    /// Show the portal pages.
    pub enabled: bool,
    pub project_id: String,
    pub api_key: String,
    /// A Google OAuth client of type "Desktop app" in the same Google Cloud project.
    pub client_id: String,
    pub client_secret: String,
}

impl PortalSettings {
    pub fn configured(&self) -> bool {
        !self.project_id.trim().is_empty() && !self.api_key.trim().is_empty() && !self.client_id.trim().is_empty()
    }
}

/// Window geometry in physical pixels, as tauri-plugin-window-state stores it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    #[serde(default)]
    pub prev_x: i32,
    #[serde(default)]
    pub prev_y: i32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default = "yes")]
    pub decorated: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

fn yes() -> bool {
    true
}

pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(APP_ID))
}

fn webview_store() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(APP_ID).join("EBWebView").join("Default").join("Local Storage").join("leveldb"))
}

impl Settings {
    pub fn load() -> Settings {
        let Some(dir) = config_dir() else { return Settings::default() };
        if let Ok(text) = std::fs::read_to_string(dir.join(SETTINGS_FILE)) {
            if let Ok(s) = serde_json::from_str(text.trim_start_matches('\u{feff}')) {
                return s;
            }
        }
        let s = webview_store().map(|d| from_webview_store(&d)).unwrap_or_default();
        s.save();
        s
    }

    pub fn save(&self) {
        let Some(dir) = config_dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join(SETTINGS_FILE), text);
        }
    }
}

/// Best-effort read of the two localStorage values the Tauri build wrote
/// (`pmcet.theme` = light|dark, `pmcet.checkAtStartup` = 1|0). LevelDB appends, so the last
/// value found in the newest file wins. Anything unreadable leaves the defaults.
fn from_webview_store(dir: &Path) -> Settings {
    let mut s = Settings::default();
    let Ok(rd) = std::fs::read_dir(dir) else { return s };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "log" || x == "ldb"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    for (_, f) in files {
        let Ok(bytes) = std::fs::read(&f) else { continue };
        if let Some(v) = last_value(&bytes, b"pmcet.theme", &[b"dark", b"light"]) {
            s.theme = if v == b"dark" { Theme::Dark } else { Theme::Light };
        }
        if let Some(v) = last_value(&bytes, b"pmcet.checkAtStartup", &[b"0", b"1"]) {
            s.check_at_startup = v != b"0";
        }
    }
    s
}

/// The value right after the last occurrence of `key` (within a few bytes of framing).
fn last_value<'a>(hay: &[u8], key: &[u8], values: &[&'a [u8]]) -> Option<&'a [u8]> {
    let mut found = None;
    let mut i = 0;
    while let Some(p) = find(&hay[i..], key) {
        let at = i + p + key.len();
        let window = &hay[at..(at + 8).min(hay.len())];
        // Chromium frames a string value as a length byte, then 0x01 (Latin-1) + bytes.
        for v in values {
            if let Some(q) = find(window, v) {
                if q <= 4 && window[..q].iter().all(|&b| b < 0x20) {
                    found = Some(*v);
                }
            }
        }
        i = at;
    }
    found
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

impl WindowState {
    pub fn load() -> Option<WindowState> {
        let text = std::fs::read_to_string(config_dir()?.join(WINDOW_FILE)).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let w: WindowState = serde_json::from_value(v.get("main")?.clone()).ok()?;
        (w.width >= 200 && w.height >= 200).then_some(w)
    }

    pub fn save(&self) {
        let Some(dir) = config_dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(WINDOW_FILE);
        // Keep other windows' entries if the file has any.
        let mut root = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .filter(|v| v.is_object())
            .unwrap_or_else(|| serde_json::json!({}));
        root["main"] = serde_json::to_value(self).unwrap_or_default();
        let _ = std::fs::write(path, root.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_out_of_a_leveldb_log() {
        let mut log = b"\x00\x01junk_https://tauri.localhost\x00\x01pmcet.theme\x05\x01light".to_vec();
        log.extend_from_slice(b"more\x00\x01pmcet.checkAtStartup\x02\x010");
        log.extend_from_slice(b"\x00\x01pmcet.theme\x04\x01dark");
        assert_eq!(last_value(&log, b"pmcet.theme", &[b"dark", b"light"]), Some(&b"dark"[..]));
        assert_eq!(last_value(&log, b"pmcet.checkAtStartup", &[b"0", b"1"]), Some(&b"0"[..]));
        assert_eq!(last_value(b"nothing", b"pmcet.theme", &[b"dark"]), None);
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","checkAtStartup":false}"#).unwrap();
        assert_eq!(s.theme, Theme::Dark);
        assert!(!s.check_at_startup);
        assert_eq!(s.window_title(), "Event Tracker");
        let s: Settings = serde_json::from_str(r#"{"businessName":"  Acme "}"#).unwrap();
        assert_eq!(s.window_title(), "Acme Event Tracker");
        assert!(s.check_at_startup);
    }

    #[test]
    fn window_state_round_trips_in_tauri_format() {
        let w = WindowState { width: 1220, height: 780, x: 10, y: 20, maximized: true, visible: true, decorated: true, ..Default::default() };
        let v = serde_json::to_value(w).unwrap();
        assert_eq!(v["width"], 1220);
        assert_eq!(v["maximized"], true);
        let back: WindowState = serde_json::from_value(v).unwrap();
        assert_eq!(back, w);
    }
}
