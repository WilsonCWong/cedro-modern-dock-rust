//! Well-known application folders. Mirrors the original .NET layout under
//! `%APPDATA%\CedroModernDock` so existing configs, icon caches and themes are
//! reused by the port without migration.

use std::path::PathBuf;

pub const APP_FOLDER: &str = "CedroModernDock";

/// `%APPDATA%\CedroModernDock` (falls back to the user profile when APPDATA is unset).
pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_FOLDER)
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn icons_cache_dir() -> PathBuf {
    app_data_dir().join("iconsCache")
}

pub fn themes_dir() -> PathBuf {
    app_data_dir().join("Themes")
}

pub fn crash_log_path() -> PathBuf {
    app_data_dir().join("crash-log.txt")
}
