//! Where the app and its data live.
//!
//! The database stays beside the exe (`tracker.db`), exactly where the Python version kept
//! it, so dropping the new exe into an old install folder keeps every record. Only when that
//! folder can't be written to (e.g. Program Files) does data go to `%LOCALAPPDATA%\PMCET`.
//! `PMCET_DATA_DIR` overrides both (used for testing).

use std::path::{Path, PathBuf};

pub const DB_FILE: &str = "tracker.db";
pub const MARKER_FILE: &str = ".pmcet_updated.json";

#[derive(Clone, Debug)]
pub struct Paths {
    pub exe: PathBuf,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn resolve() -> Paths {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("EventTracker.exe"));
        let exe_dir = exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let data_dir = if let Some(dir) = std::env::var_os("PMCET_DATA_DIR") {
            PathBuf::from(dir)
        } else if exe_dir.join(DB_FILE).exists() || writable(&exe_dir) {
            exe_dir.clone()
        } else {
            let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            base.join("PMCET")
        };
        let _ = std::fs::create_dir_all(&data_dir);
        Paths { exe, exe_dir, data_dir }
    }

    pub fn db(&self) -> PathBuf {
        self.data_dir.join(DB_FILE)
    }
    pub fn backups(&self) -> PathBuf {
        self.data_dir.join("backups")
    }
    pub fn marker(&self) -> PathBuf {
        self.data_dir.join(MARKER_FILE)
    }
    /// Whether the exe can replace itself in place.
    pub fn exe_dir_writable(&self) -> bool {
        writable(&self.exe_dir)
    }
}

pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".pmcet_write_probe_{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}
