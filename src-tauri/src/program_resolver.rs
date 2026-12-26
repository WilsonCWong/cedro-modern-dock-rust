//! Resolves a user-selected executable, handling Squirrel-installed apps
//! (e.g. Discord) where the user picks `Update.exe` but the real app lives
//! inside an `app-x.y.z` subfolder.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedProgramSelection {
    pub executable_path: String,
    pub label: String,
}

pub fn resolve(selected_executable: &str) -> ResolvedProgramSelection {
    let normalized = normalize(selected_executable);
    let resolved = resolve_squirrel_executable(&normalized);
    let label = strip_extension(&file_name(&resolved));
    ResolvedProgramSelection {
        executable_path: resolved,
        label,
    }
}

fn normalize(path: &str) -> String {
    match std::path::absolute(path) {
        Ok(p) => {
            let s = p.to_string_lossy().to_string();
            // std::path::absolute keeps `\\?\` only if input had it; strip for consistency.
            s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
        }
        Err(_) => path.to_string(),
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn strip_extension(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(idx) if idx > 0 => file_name[..idx].to_string(),
        _ => file_name.to_string(),
    }
}

fn resolve_squirrel_executable(selected: &str) -> String {
    if !file_name(selected).eq_ignore_ascii_case("Update.exe") {
        return selected.to_string();
    }
    let Some(install_dir) = Path::new(selected).parent() else {
        return selected.to_string();
    };
    let install_folder_name = install_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let Ok(read_dir) = std::fs::read_dir(install_dir) else {
        return selected.to_string();
    };
    let mut app_dirs: Vec<(std::time::SystemTime, PathBuf)> = read_dir
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.len() >= 4 && name[..4].eq_ignore_ascii_case("app-")
        })
        .map(|e| {
            let modified = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            (modified, e.path())
        })
        .collect();
    // Most recently modified app-* directory first.
    app_dirs.sort_by(|a, b| b.0.cmp(&a.0));

    for (_, app_dir) in app_dirs {
        let preferred = app_dir.join(format!("{install_folder_name}.exe"));
        if preferred.is_file() {
            return preferred.to_string_lossy().to_string();
        }
        if let Some(fallback) = find_first_executable(&app_dir) {
            return fallback.to_string_lossy().to_string();
        }
    }
    selected.to_string()
}

fn find_first_executable(app_dir: &Path) -> Option<PathBuf> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(app_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.extension()
                .map(|e| e.to_string_lossy().eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
        })
        .filter(|p| {
            !p.file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case("Update.exe"))
                .unwrap_or(false)
        })
        .collect();
    names.sort_by(|a, b| {
        let na = a.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let nb = b.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        na.cmp(&nb)
    });
    names.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_executable_keeps_path_and_strips_extension_for_label() {
        let dir = std::env::temp_dir().join(format!("CedroRustSelTest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("My Tool.exe");
        std::fs::write(&exe, "").unwrap();
        let r = resolve(exe.to_str().unwrap());
        assert_eq!(r.label, "My Tool");
        assert!(r.executable_path.ends_with("My Tool.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sets a directory's modification time explicitly so the test does not
    /// depend on filesystem timestamp granularity or lazy directory updates.
    fn set_dir_modified(dir: &Path, unix_secs: u64) {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .access_mode(0x0100) // FILE_WRITE_ATTRIBUTES
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(dir)
            .unwrap();
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(unix_secs);
        file.set_times(std::fs::FileTimes::new().set_modified(when)).unwrap();
    }

    #[test]
    fn squirrel_updater_resolves_latest_app_folder() {
        let dir = std::env::temp_dir().join(format!("CedroRustSquirrelTest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let install = dir.join("MyApp");
        let old = install.join("app-1.0.0");
        let new = install.join("app-2.0.0");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(install.join("Update.exe"), "").unwrap();
        std::fs::write(old.join("MyApp.exe"), "").unwrap();
        std::fs::write(new.join("MyApp.exe"), "").unwrap();
        set_dir_modified(&old, 1_600_000_000);
        set_dir_modified(&new, 1_700_000_000);
        let r = resolve(install.join("Update.exe").to_str().unwrap());
        assert_eq!(r.label, "MyApp");
        assert!(r.executable_path.ends_with(r"app-2.0.0\MyApp.exe"), "{}", r.executable_path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
