//! Third-party themes stored as folders under `%APPDATA%\CedroModernDock\Themes`,
//! one folder per theme, each with a `theme.json` and optional images.
//!
//! Packages (`.zip` / `.cedrotheme`) are validated before anything is written:
//! only data files are extracted, paths cannot escape the theme folder, and
//! archive size and entry count are bounded.

use super::manifest::{ThemeManifest, ThemeSeparatorSection};
use super::parser::{self, is_safe_relative_path, is_valid_id, LoadedTheme, ThemeError, MANIFEST_FILE_NAME};
use super::rawzip::{self, ReadLimitError};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const PACKAGE_EXTENSION: &str = ".cedrotheme";
const MAX_ENTRIES: usize = 200;
const MAX_TOTAL_BYTES: u64 = 25 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

const ALLOWED_EXTENSIONS: &[&str] = &[".json", ".png", ".jpg", ".jpeg", ".bmp", ".webp", ".gif", ".txt", ".md"];

pub struct FileSystemThemeRepository {
    pub themes_dir: PathBuf,
}

fn err(msg: impl Into<String>) -> ThemeError {
    ThemeError(msg.into())
}

fn io_err(e: io::Error) -> ThemeError {
    ThemeError(e.to_string())
}

pub(crate) fn random_tag() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let c = COUNTER.fetch_add(1, Ordering::SeqCst) as u64;
    let v = nanos ^ (c.wrapping_mul(0x9E37_79B9_7F4A_7C15)) ^ ((std::process::id() as u64) << 32);
    format!("{:08x}", (v & 0xFFFF_FFFF) as u32)
}

fn ext_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default()
}

fn allowed_extension(path: &str) -> bool {
    ALLOWED_EXTENSIONS.contains(&ext_lower(path).as_str())
}

fn same_path(a: &Path, b: &Path) -> bool {
    let na = fs::canonicalize(a).unwrap_or_else(|_| std::path::absolute(a).unwrap_or_else(|_| a.to_path_buf()));
    let nb = fs::canonicalize(b).unwrap_or_else(|_| std::path::absolute(b).unwrap_or_else(|_| b.to_path_buf()));
    trim_sep(&na).eq_ignore_ascii_case(&trim_sep(&nb))
}

fn trim_sep(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    let trimmed = s.trim_end_matches(['\\', '/']);
    // Keep a root like "C:\" intact enough for comparison.
    if trimmed.is_empty() {
        s
    } else {
        trimmed.to_string()
    }
}

fn path_starts_with_ignore_case(full: &str, root_with_sep: &str) -> bool {
    full.to_lowercase().starts_with(&root_with_sep.to_lowercase())
}

fn read_manifest(directory: &Path, expected_id: &str) -> Result<LoadedTheme, ThemeError> {
    let path = directory.join(MANIFEST_FILE_NAME);
    let len = fs::metadata(&path).map_err(io_err)?.len();
    if len > MAX_MANIFEST_BYTES {
        return Err(err("theme.json is too large."));
    }
    let text = fs::read_to_string(&path).map_err(io_err)?;
    let theme = parser::parse(&text, Some(directory), false)?;
    if !theme.id().eq_ignore_ascii_case(expected_id) {
        return Err(err(format!(
            "Theme id '{}' does not match folder '{}'. Rename the folder to match the id, then refresh the theme list.",
            theme.id(),
            expected_id
        )));
    }
    Ok(theme)
}

fn check_reserved(id: &str, is_reserved: &dyn Fn(&str) -> bool) -> Result<(), ThemeError> {
    if is_reserved(id) {
        Err(err(format!("The id '{id}' is reserved by a built-in theme.")))
    } else {
        Ok(())
    }
}

/// Collects files recursively as (relative path, size), ignoring unreadable dirs.
fn collect_files(root: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((path, size));
            }
        }
    }
    Ok(out)
}

impl FileSystemThemeRepository {
    pub fn new(themes_dir: impl Into<PathBuf>) -> Self {
        FileSystemThemeRepository {
            themes_dir: themes_dir.into(),
        }
    }

    /// Loads every valid installed theme. Broken ones are reported in errors.
    pub fn load_all(&self) -> (Vec<LoadedTheme>, Vec<String>) {
        let mut themes = Vec::new();
        let mut errors = Vec::new();
        let Ok(entries) = fs::read_dir(&self.themes_dir) else {
            return (themes, errors);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if !path.join(MANIFEST_FILE_NAME).is_file() {
                continue;
            }
            match read_manifest(&path, &name) {
                Ok(theme) => themes.push(theme),
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
        (themes, errors)
    }

    /// Installs a theme from a `.zip`/`.cedrotheme` archive, a folder
    /// containing `theme.json`, or a direct `theme.json` path. An installed
    /// theme with the same id is replaced.
    pub fn install(&self, package_path: &Path, is_reserved: &dyn Fn(&str) -> bool) -> Result<LoadedTheme, ThemeError> {
        if package_path.is_dir() {
            return self.install_from_folder(package_path, is_reserved);
        }
        if package_path.is_file() {
            let file_name = package_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if file_name.eq_ignore_ascii_case(MANIFEST_FILE_NAME) {
                let parent = package_path.parent().unwrap_or_else(|| Path::new(""));
                return self.install_from_folder(parent, is_reserved);
            }
            return self.install_from_archive(package_path, is_reserved);
        }
        Err(err(format!("'{}' does not exist.", package_path.display())))
    }

    fn install_from_folder(&self, source_dir: &Path, is_reserved: &dyn Fn(&str) -> bool) -> Result<LoadedTheme, ThemeError> {
        let manifest_path = source_dir.join(MANIFEST_FILE_NAME);
        if !manifest_path.is_file() {
            return Err(err("No theme.json found in this folder."));
        }
        if fs::metadata(&manifest_path).map_err(io_err)?.len() > MAX_MANIFEST_BYTES {
            return Err(err("theme.json is too large."));
        }
        let text = fs::read_to_string(&manifest_path).map_err(io_err)?;
        let probe = parser::parse(&text, Some(source_dir), false)?;
        check_reserved(probe.id(), is_reserved)?;

        let target = self.target_for(probe.id())?;
        if same_path(source_dir, &target) {
            return Ok(probe); // already in place
        }

        let all_files = collect_files(source_dir).map_err(io_err)?;
        let files: Vec<&(PathBuf, u64)> = all_files.iter().filter(|(p, _)| allowed_extension(&p.to_string_lossy())).collect();
        let total: u64 = files.iter().map(|(_, s)| *s).sum();
        if files.len() > MAX_ENTRIES || total > MAX_TOTAL_BYTES {
            return Err(err("The theme folder is too large."));
        }

        let staging = self.staging_dir()?;
        let result = (|| -> Result<LoadedTheme, ThemeError> {
            for (file, _) in &files {
                let rel = file.strip_prefix(source_dir).map_err(|e| err(e.to_string()))?;
                let dest = staging.join(rel);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(io_err)?;
                }
                fs::copy(file, &dest).map_err(io_err)?;
            }
            self.commit(&staging, &target, probe.id(), is_reserved)
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }

    fn install_from_archive(&self, archive_path: &Path, is_reserved: &dyn Fn(&str) -> bool) -> Result<LoadedTheme, ThemeError> {
        // Raw central-directory read: keeps duplicate entry names and their
        // original order, unlike the zip crate's name-keyed archive index.
        let entries = rawzip::read_entries(archive_path).map_err(|_| err("The file is not a valid theme package (zip)."))?;

        if entries.len() > MAX_ENTRIES {
            return Err(err("The theme package contains too many files."));
        }
        let declared_total: u64 = entries.iter().fold(0u64, |acc, e| acc.saturating_add(e.size));
        if declared_total > MAX_TOTAL_BYTES {
            return Err(err("The theme package is too large."));
        }
        let names: Vec<String> = entries.iter().map(|e| e.name.replace('\\', "/")).collect();

        // theme.json at the root, or inside a single top-level folder.
        let manifest_entry = entries
            .iter()
            .zip(names.iter())
            .enumerate()
            .filter(|(_, (e, _))| !e.is_dir)
            .filter_map(|(idx, (_, name))| {
                let file_name = name.rsplit('/').next().unwrap_or("");
                if !file_name.eq_ignore_ascii_case(MANIFEST_FILE_NAME) {
                    return None;
                }
                let depth = name.matches('/').count();
                if depth <= 1 { Some((depth, idx)) } else { None }
            })
            .min_by_key(|(depth, _)| *depth);
        let Some((_depth, manifest_index)) = manifest_entry else {
            return Err(err("No theme.json found in the package."));
        };
        let manifest_entry = &entries[manifest_index];
        if manifest_entry.size > MAX_MANIFEST_BYTES {
            return Err(err("theme.json is too large."));
        }
        let manifest_full = &names[manifest_index];
        let manifest_name_len = manifest_full.rsplit('/').next().unwrap_or("").len();
        let prefix = manifest_full[..manifest_full.len() - manifest_name_len].to_string();

        let json_bytes = match rawzip::read_entry_data(archive_path, manifest_entry, MAX_MANIFEST_BYTES) {
            Ok(b) => b,
            Err(ReadLimitError::TooLarge) => return Err(err("theme.json is too large.")),
            Err(ReadLimitError::Other(e)) => return Err(err(e)),
        };
        let json = String::from_utf8_lossy(&json_bytes);
        let probe = parser::parse(&json, None, false)?;
        check_reserved(probe.id(), is_reserved)?;

        let staging = self.staging_dir()?;
        let result = (|| -> Result<LoadedTheme, ThemeError> {
            let staging_root = std::path::absolute(&staging).map_err(io_err)?;
            let mut staging_root_str = trim_sep(&staging_root);
            staging_root_str.push('\\');
            let mut extracted: HashSet<String> = HashSet::new();
            let mut budget = MAX_TOTAL_BYTES;
            for (entry, name) in entries.iter().zip(names.iter()) {
                if !name.starts_with(&prefix) || name.ends_with('/') || entry.is_dir {
                    continue;
                }
                let rel = &name[prefix.len()..];
                if !is_safe_relative_path(rel) {
                    continue;
                }
                if !allowed_extension(rel) {
                    continue;
                }
                let dest = staging.join(rel.replace('/', "\\"));
                let dest_abs = std::path::absolute(&dest).map_err(io_err)?;
                if !path_starts_with_ignore_case(&dest_abs.to_string_lossy(), &staging_root_str) {
                    continue;
                }
                let key = trim_sep(&dest_abs).to_lowercase();
                if !extracted.insert(key) {
                    return Err(err(format!("The theme package contains a duplicate file: '{rel}'.")));
                }
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(io_err)?;
                }
                let data = match rawzip::read_entry_data(archive_path, entry, budget) {
                    Ok(d) => d,
                    Err(ReadLimitError::TooLarge) => return Err(err("The theme package is too large.")),
                    Err(ReadLimitError::Other(e)) => return Err(err(e)),
                };
                budget -= data.len() as u64;
                fs::write(&dest, &data).map_err(io_err)?;
            }
            self.commit(&staging, &self.target_for(probe.id())?, probe.id(), is_reserved)
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }

    /// Validates the staged copy, then swaps it into place.
    fn commit(&self, staging: &Path, target: &Path, expected_id: &str, is_reserved: &dyn Fn(&str) -> bool) -> Result<LoadedTheme, ThemeError> {
        let mut staged = read_manifest(staging, expected_id)?;
        check_reserved(staged.id(), is_reserved)?;
        fs::create_dir_all(&self.themes_dir).map_err(io_err)?;
        let mut previous: Option<PathBuf> = None;
        if target.exists() {
            let prev = self.themes_dir.join(format!(".previous-{}", random_tag()));
            fs::rename(target, &prev).map_err(io_err)?;
            previous = Some(prev);
        }
        if let Err(e) = fs::rename(staging, target) {
            if let Some(prev) = &previous {
                if !target.exists() {
                    let _ = fs::rename(prev, target);
                }
            }
            return Err(io_err(e));
        }
        if let Some(prev) = previous {
            let _ = fs::remove_dir_all(prev);
        }
        staged.directory = Some(target.to_path_buf());
        Ok(staged)
    }

    pub fn delete(&self, theme_id: &str) -> Result<bool, ThemeError> {
        if !is_valid_id(theme_id) {
            return Ok(false);
        }
        let target = self.target_for(theme_id)?;
        if !target.is_dir() {
            return Ok(false);
        }
        read_manifest(&target, theme_id)?;
        fs::remove_dir_all(&target).map_err(io_err)?;
        Ok(true)
    }

    pub fn save(&self, manifest: &ThemeManifest) -> Result<LoadedTheme, ThemeError> {
        if !is_valid_id(&manifest.id) {
            return Err(err(format!("Invalid theme id '{}'.", manifest.id)));
        }
        let target = self.target_for(&manifest.id)?;
        fs::create_dir_all(&target).map_err(io_err)?;
        let json = manifest.to_json();
        fs::write(target.join(MANIFEST_FILE_NAME), &json).map_err(io_err)?;
        parser::parse(&json, Some(&target), false)
    }

    pub fn export(&self, theme_id: &str, destination_file: &Path) -> Result<(), ThemeError> {
        let source = self.target_for(theme_id)?;
        if !source.is_dir() {
            return Err(err(format!("Theme '{theme_id}' is not installed.")));
        }
        read_manifest(&source, theme_id)?;
        if destination_file.exists() {
            fs::remove_file(destination_file).map_err(io_err)?;
        }
        let out = fs::File::create(destination_file).map_err(io_err)?;
        let mut writer = ZipWriter::new(out);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let files = collect_files(&source).map_err(io_err)?;
        // Include the base directory, like ZipFile.CreateFromDirectory(includeBaseDirectory: true).
        writer.add_directory(format!("{theme_id}/"), options).map_err(|e| err(e.to_string()))?;
        let mut sorted: Vec<(String, PathBuf)> = files
            .into_iter()
            .map(|(p, _)| {
                let rel = p.strip_prefix(&source).map(|r| r.to_path_buf()).unwrap_or_default();
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                (format!("{theme_id}/{rel_str}"), p)
            })
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in sorted {
            writer.start_file(name, options).map_err(|e| err(e.to_string()))?;
            let data = fs::read(&path).map_err(io_err)?;
            writer.write_all(&data).map_err(io_err)?;
        }
        writer.finish().map_err(|e| err(e.to_string()))?;
        Ok(())
    }

    fn target_for(&self, theme_id: &str) -> Result<PathBuf, ThemeError> {
        if !is_valid_id(theme_id) {
            return Err(err(format!("Invalid theme id '{theme_id}'.")));
        }
        Ok(self.themes_dir.join(theme_id))
    }

    fn staging_dir(&self) -> Result<PathBuf, ThemeError> {
        let dir = self.themes_dir.join(format!(".staging-{}", random_tag()));
        fs::create_dir_all(&dir).map_err(io_err)?;
        Ok(dir)
    }
}

/// Marker so unused-import warnings do not fire when features change.
#[allow(dead_code)]
fn _unused(_: Option<ThemeSeparatorSection>) {}

#[cfg(test)]
mod tests {
    use super::super::manifest::*;
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use zip::ZipArchive;

    struct Fixture {
        temp: PathBuf,
        themes_dir: PathBuf,
        repo: FileSystemThemeRepository,
    }

    impl Fixture {
        fn new(tag: &str) -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let temp = std::env::temp_dir().join(format!(
                "CedroRustRepoTest_{}_{}_{}",
                tag,
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&temp);
            fs::create_dir_all(&temp).unwrap();
            let themes_dir = temp.join("Themes");
            let repo = FileSystemThemeRepository::new(&themes_dir);
            Fixture { temp, themes_dir, repo }
        }
        fn manifest(id: &str, name: &str) -> String {
            format!("{{ \"schemaVersion\": 1, \"id\": \"{id}\", \"name\": \"{name}\", \"indicator\": {{ \"style\": \"image\", \"image\": \"img/dot.png\" }} }}")
        }
        fn make_source_folder(&self, id: &str, name: &str) -> PathBuf {
            let dir = self.temp.join(format!("src-{}", random_tag()));
            fs::create_dir_all(dir.join("img")).unwrap();
            fs::write(dir.join("theme.json"), Self::manifest(id, name)).unwrap();
            fs::write(dir.join("img").join("dot.png"), "png").unwrap();
            fs::write(dir.join("readme.txt"), "hello").unwrap();
            dir
        }
        fn make_zip(&self, entries: &[(&str, &str)]) -> PathBuf {
            let path = self.temp.join(format!("pkg-{}{}", random_tag(), PACKAGE_EXTENSION));
            let file = fs::File::create(&path).unwrap();
            let mut zip = ZipWriter::new(file);
            for (name, content) in entries {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        }
        fn no_staging(&self) -> bool {
            if !self.themes_dir.exists() {
                return true;
            }
            fs::read_dir(&self.themes_dir)
                .unwrap()
                .flatten()
                .all(|e| !e.file_name().to_string_lossy().starts_with(".staging-"))
        }
        fn all_files(&self) -> Vec<PathBuf> {
            collect_files(&self.temp).unwrap().into_iter().map(|(p, _)| p).collect()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.temp);
        }
    }

    #[test]
    fn load_all_missing_folder_is_empty() {
        let f = Fixture::new("missing");
        let (themes, errors) = f.repo.load_all();
        assert!(themes.is_empty() && errors.is_empty());
    }

    #[test]
    fn installs_from_folder_filtering_extensions() {
        let f = Fixture::new("folder");
        let src = f.make_source_folder("my-theme", "Test");
        fs::write(src.join("evil.exe"), "MZ").unwrap();
        let theme = f.repo.install(&src, &|_| false).unwrap();
        let target = f.themes_dir.join("my-theme");
        assert_eq!(theme.id(), "my-theme");
        assert_eq!(theme.directory.as_deref(), Some(target.as_path()));
        assert!(target.join("theme.json").is_file());
        assert!(target.join("img").join("dot.png").is_file());
        assert!(target.join("readme.txt").is_file());
        assert!(!target.join("evil.exe").exists());
        assert!(theme.resolve_file(theme.manifest.indicator.as_ref().unwrap().image.as_deref()).is_some());
        assert!(src.is_dir());
        assert!(f.no_staging());
    }

    #[test]
    fn installs_from_theme_json_file_path() {
        let f = Fixture::new("jsonfile");
        let src = f.make_source_folder("from-file", "Test");
        let theme = f.repo.install(&src.join("theme.json"), &|_| false).unwrap();
        assert_eq!(theme.id(), "from-file");
        assert!(f.themes_dir.join("from-file").join("img").join("dot.png").is_file());
    }

    #[test]
    fn installs_zip_root_and_nested() {
        let f = Fixture::new("zip");
        let m = Fixture::manifest("zip-root", "Test");
        let zip = f.make_zip(&[("theme.json", &m), ("img/dot.png", "png"), ("notes.md", "# hi")]);
        let theme = f.repo.install(&zip, &|_| false).unwrap();
        assert_eq!(theme.id(), "zip-root");
        let target = f.themes_dir.join("zip-root");
        assert!(target.join("theme.json").is_file());
        assert!(target.join("img").join("dot.png").is_file());
        assert!(target.join("notes.md").is_file());
        assert!(theme.warnings.is_empty());
        assert!(f.no_staging());

        let m2 = Fixture::manifest("zip-nested", "Test");
        let zip = f.make_zip(&[
            ("MyTheme/theme.json", &m2),
            ("MyTheme/img/dot.png", "png"),
            ("other/ignored.png", "x"),
            ("toplevel.png", "x"),
        ]);
        let theme = f.repo.install(&zip, &|_| false).unwrap();
        let target = f.themes_dir.join("zip-nested");
        assert_eq!(theme.id(), "zip-nested");
        assert!(target.join("img").join("dot.png").is_file());
        assert!(!target.join("MyTheme").exists());
        assert!(!target.join("toplevel.png").exists());
        assert!(!target.join("other").exists());
    }

    #[test]
    fn rejects_deep_manifest_and_zip_slip_is_ignored() {
        let f = Fixture::new("slip");
        let deep = Fixture::manifest("deep", "T");
        let zip = f.make_zip(&[("a/b/theme.json", &deep)]);
        assert!(f.repo.install(&zip, &|_| false).is_err());
        assert!(!f.themes_dir.join("deep").exists());
        assert!(f.no_staging());

        let m = Fixture::manifest("slip", "T");
        let zip = f.make_zip(&[
            ("x/theme.json", &m),
            ("x/../../evil.png", "evil"),
            ("x/../evil2.png", "evil"),
            ("x/..\\..\\evil3.png", "evil"),
            ("x/sub/../../../evil4.png", "evil"),
            ("../evil.json", "evil"),
            ("../../evil5.json", "evil"),
            ("x/C:/evil6.png", "evil"),
            ("x/ok.png", "ok"),
        ]);
        let theme = f.repo.install(&zip, &|_| false).unwrap();
        assert_eq!(theme.id(), "slip");
        let target = f.themes_dir.join("slip");
        assert!(target.join("ok.png").is_file());
        assert!(f.all_files().iter().all(|p| !p.file_name().unwrap().to_string_lossy().starts_with("evil")));
        for p in f.all_files() {
            let full = std::path::absolute(&p).unwrap().to_string_lossy().to_lowercase();
            let root = std::path::absolute(&target).unwrap().to_string_lossy().to_lowercase();
            if p.starts_with(&f.themes_dir) && !p.ends_with("THEMES.md") {
                assert!(full == root || full.starts_with(&(root + "\\")), "{full}");
            }
        }
        assert!(f.no_staging());
    }

    #[test]
    fn disallowed_extensions_are_not_extracted() {
        let f = Fixture::new("ext");
        let m = Fixture::manifest("ext", "T");
        let zip = f.make_zip(&[
            ("theme.json", &m), ("tool.exe", "MZ"), ("lib.dll", "MZ"), ("script.ps1", "x"),
            ("run.bat", "x"), ("img/dot.png", "png"), ("img/hidden.png.exe", "MZ"),
        ]);
        f.repo.install(&zip, &|_| false).unwrap();
        let target = f.themes_dir.join("ext");
        assert!(target.join("theme.json").is_file());
        assert!(target.join("img").join("dot.png").is_file());
        for bad in ["tool.exe", "lib.dll", "script.ps1", "run.bat", "img/hidden.png.exe"] {
            assert!(!target.join(bad).exists(), "{bad}");
        }
    }

    #[test]
    fn same_id_replaces_previous_install_and_reserved_is_rejected() {
        let f = Fixture::new("replace");
        let m1 = Fixture::manifest("dup", "First");
        f.repo.install(&f.make_zip(&[("theme.json", &m1), ("img/dot.png", "png"), ("old.png", "old")]), &|_| false).unwrap();
        let m2 = Fixture::manifest("dup", "Second");
        let second = f.repo.install(&f.make_zip(&[("theme.json", &m2), ("img/dot.png", "png")]), &|_| false).unwrap();
        assert_eq!(second.name(), "Second");
        let target = f.themes_dir.join("dup");
        assert!(!target.join("old.png").exists());
        let (all, errors) = f.repo.load_all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name(), "Second");
        assert!(errors.is_empty());

        let reserved = f.make_zip(&[("theme.json", &Fixture::manifest("cedro", "T")), ("img/dot.png", "png")]);
        assert!(f.repo.install(&reserved, &|id| id == "cedro").is_err());
        assert!(!f.themes_dir.join("cedro").exists());

        // Keeping existing install when reserved-id callback rejects the update
        let keep = f.make_zip(&[("theme.json", &Fixture::manifest("keep", "Other")), ("img/dot.png", "png")]);
        assert!(f.repo.install(&keep, &|id| id == "keep").is_err());
        assert!(!f.themes_dir.join("keep").exists());
    }

    #[test]
    fn invalid_packages_leave_no_staging_or_installed_files() {
        let f = Fixture::new("invalid");
        let bad_manifests = ["{ not json", "{ \"id\": \"Bad Id\", \"name\": \"X\" }", "{ \"id\": \"no-name\" }", "{ \"schemaVersion\": 99, \"id\": \"future\", \"name\": \"X\" }"];
        for m in bad_manifests {
            let zip = f.make_zip(&[("theme.json", m), ("img/dot.png", "png")]);
            assert!(f.repo.install(&zip, &|_| false).is_err(), "{m}");
        }
        let empty = f.temp.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(f.repo.install(&empty, &|_| false).is_err());

        let no_manifest = f.make_zip(&[("img/dot.png", "png")]);
        assert!(f.repo.install(&no_manifest, &|_| false).is_err());

        let fake = f.temp.join("fake.cedrotheme");
        fs::write(&fake, "this is not a zip").unwrap();
        assert!(f.repo.install(&fake, &|_| false).is_err());
        assert!(f.repo.install(&f.temp.join("nope.zip"), &|_| false).is_err());
        assert!(!f.themes_dir.exists() || fs::read_dir(&f.themes_dir).unwrap().next().is_none());
        assert!(f.no_staging());
    }

    /// Builds a stored (uncompressed) zip that may contain duplicate entry
    /// names; the zip crate's writer refuses those, while .NET's ZipArchive
    /// allows creating them.
    fn make_raw_zip(path: &Path, entries: &[(&str, &str)]) {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        }
        let mut out: Vec<u8> = Vec::new();
        let mut central: Vec<u8> = Vec::new();
        for (name, content) in entries {
            let name_bytes = name.as_bytes();
            let data = content.as_bytes();
            let crc = crc32(data);
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra
            central.extend_from_slice(&0u16.to_le_bytes()); // comment
            central.extend_from_slice(&0u16.to_le_bytes()); // disk
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        fs::write(path, out).unwrap();
    }

    #[test]
    fn duplicate_manifests_are_rejected_and_keep_existing() {
        let f = Fixture::new("dupmanifest");
        f.repo.install(&f.make_source_folder("keep", "Original"), &|_| false).unwrap();
        for dup in ["theme.json", "THEME.JSON"] {
            let zip_path = f.temp.join(format!("dup-{}.cedrotheme", random_tag()));
            let first = Fixture::manifest("keep", "First");
            let second = Fixture::manifest("another-id", "Replacement");
            make_raw_zip(&zip_path, &[("theme.json", &first), (dup, &second)]);
            assert!(f.repo.install(&zip_path, &|_| false).is_err(), "{dup}");
            let (all, _) = f.repo.load_all();
            assert_eq!(all.len(), 1);
            assert_eq!(all[0].name(), "Original");
            assert!(!f.themes_dir.join("another-id").exists());
            assert!(f.no_staging());
        }
    }

    #[test]
    fn too_many_entries_rejected() {
        let f = Fixture::new("many");
        let m = Fixture::manifest("big", "T");
        let mut entries: Vec<(String, String)> = vec![("theme.json".into(), m)];
        for i in 0..200 {
            entries.push((format!("f{i}.txt"), "x".into()));
        }
        let refs: Vec<(&str, &str)> = entries.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let zip = f.make_zip(&refs);
        assert!(f.repo.install(&zip, &|_| false).is_err());
        assert!(!f.themes_dir.exists() || fs::read_dir(&f.themes_dir).unwrap().next().is_none());
    }

    #[test]
    fn delete_export_and_identity_checks() {
        let f = Fixture::new("delete");
        let first = f.repo.install(&f.make_source_folder("first", "First"), &|_| false).unwrap();
        let second = f.repo.install(&f.make_source_folder("second", "Second"), &|_| false).unwrap();
        let dest = f.temp.join("existing.cedrotheme");
        fs::write(&dest, "keep existing export").unwrap();
        fs::write(first.directory.as_ref().unwrap().join("theme.json"), Fixture::manifest("second", "Test")).unwrap();
        assert!(f.repo.export("first", &dest).is_err());
        assert!(f.repo.delete("first").is_err());
        assert!(first.directory.as_ref().unwrap().is_dir());
        assert!(second.directory.as_ref().unwrap().is_dir());
        assert_eq!(fs::read_to_string(&dest).unwrap(), "keep existing export");
        let (all, errors) = f.repo.load_all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id(), "second");
        assert_eq!(errors.len(), 1);

        assert!(!f.repo.delete("../victim").unwrap());
        assert!(!f.repo.delete("") .unwrap());
        assert!(f.repo.delete("second").unwrap());
        assert!(!f.repo.delete("second").unwrap());
        assert!(f.repo.export("nope", &f.temp.join("x.zip")).is_err());
    }

    #[test]
    fn save_round_trip_and_export_reinstall() {
        let f = Fixture::new("save");
        let manifest = ThemeManifest {
            schema_version: 1,
            id: "saved".into(),
            name: "Saved Théme".into(),
            author: Some("Me".into()),
            version: None,
            description: None,
            website: None,
            dock: Some(ThemeDockSection {
                background: Some("#FF102030".into()),
                opacity: Some(0.5),
                corner_radius: Some(12),
                gradient: Some(vec!["#FF000000".into(), "#FFFFFFFF".into()]),
                ..Default::default()
            }),
            icons: None,
            indicator: Some(ThemeIndicatorSection { style: Some("pill".into()), color: Some("#FFFF0000".into()), size: Some(5.0), image: None }),
            separator: None,
            tooltip: None,
            menu: Some(ThemeMenuSection { accent: Some("#FF00FF00".into()), ..Default::default() }),
        };
        let saved = f.repo.save(&manifest).unwrap();
        assert_eq!(saved.id(), "saved");
        assert!(saved.warnings.is_empty());
        let (all, errors) = f.repo.load_all();
        assert!(errors.is_empty());
        let loaded = &all[0];
        assert_eq!(loaded.name(), "Saved Théme");
        assert_eq!(loaded.manifest.author.as_deref(), Some("Me"));
        let dock = loaded.manifest.dock.as_ref().unwrap();
        assert_eq!(dock.background.as_deref(), Some("#FF102030"));
        assert_eq!(dock.opacity, Some(0.5));
        assert_eq!(dock.corner_radius, Some(12));
        assert_eq!(dock.gradient, Some(vec!["#FF000000".into(), "#FFFFFFFF".into()]));
        assert_eq!(loaded.manifest.indicator.as_ref().unwrap().style.as_deref(), Some("pill"));
        assert_eq!(loaded.manifest.indicator.as_ref().unwrap().size, Some(5.0));
        assert_eq!(loaded.manifest.menu.as_ref().unwrap().accent.as_deref(), Some("#FF00FF00"));
        assert!(loaded.manifest.tooltip.is_none());
        let json = fs::read_to_string(f.themes_dir.join("saved").join("theme.json")).unwrap();
        assert!(!json.contains("null"));
        assert!(json.contains("Théme"));
        assert!(f.repo.save(&ThemeManifest { id: "../x".into(), name: "X".into(), ..Default::default() }).is_err());
        assert!(f.repo.save(&ThemeManifest { id: "".into(), name: "X".into(), ..Default::default() }).is_err());

        // Export and reinstall
        let exported = f.make_source_folder("exported", "Exported");
        f.repo.install(&exported, &|_| false).unwrap();
        let package = f.temp.join("out.cedrotheme");
        fs::write(&package, "stale").unwrap();
        f.repo.export("exported", &package).unwrap();
        let mut zip = ZipArchive::new(fs::File::open(&package).unwrap()).unwrap();
        let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().replace('\\', "/")).collect();
        assert!(names.iter().any(|n| n == "exported/theme.json"), "{names:?}");
        assert!(f.repo.delete("exported").unwrap());
        let reinstalled = f.repo.install(&package, &|_| false).unwrap();
        assert_eq!(reinstalled.id(), "exported");
        assert_eq!(reinstalled.name(), "Exported");
        assert!(f.themes_dir.join("exported").join("img").join("dot.png").is_file());
        assert!(reinstalled.resolve_file(Some("img/dot.png")).is_some());
    }

    #[test]
    fn load_all_reports_renamed_broken_and_oversized() {
        let f = Fixture::new("loadall");
        let installed = f.repo.install(&f.make_source_folder("original", "Original"), &|_| false).unwrap();
        fs::rename(installed.directory.unwrap(), f.themes_dir.join("renamed")).unwrap();
        f.repo.install(&f.make_source_folder("valid", "Valid"), &|_| false).unwrap();
        let (themes, errors) = f.repo.load_all();
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].id(), "valid");
        assert!(errors.iter().any(|e| e.contains("original") && e.contains("renamed")));
        assert!(f.themes_dir.join("renamed").is_dir());

        // Case-different folder name is accepted
        let inst = f.repo.install(&f.make_source_folder("my-theme", "Mine"), &|_| false).unwrap();
        fs::rename(inst.directory.unwrap(), f.themes_dir.join("MY-THEME")).unwrap();
        let (themes, _) = f.repo.load_all();
        assert!(themes.iter().any(|t| t.id() == "my-theme"));

        // Broken, nameless, no-manifest, loose file, oversized
        let broken = f.themes_dir.join("broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("theme.json"), "{ nope").unwrap();
        let noname = f.themes_dir.join("noname");
        fs::create_dir_all(&noname).unwrap();
        fs::write(noname.join("theme.json"), "{ \"id\": \"noname\" }").unwrap();
        fs::create_dir_all(f.themes_dir.join("no-manifest")).unwrap();
        fs::write(f.themes_dir.join("THEMES.md"), "# guide").unwrap();
        let huge = f.themes_dir.join("huge");
        fs::create_dir_all(&huge).unwrap();
        fs::write(huge.join("theme.json"), format!("{{ \"id\": \"huge\", \"name\": \"H\", \"description\": \"{}\" }}", "x".repeat(300 * 1024))).unwrap();
        let (_, errors) = f.repo.load_all();
        assert!(errors.iter().any(|e| e.starts_with("broken:")));
        assert!(errors.iter().any(|e| e.starts_with("noname:")));
        assert!(errors.iter().any(|e| e.starts_with("huge:") && e.contains("too large")));

        // Installing from the installed folder is a no-op
        let again = f.repo.install(&f.themes_dir.join("valid"), &|_| false).unwrap();
        assert_eq!(again.id(), "valid");
    }
}
