//! Persistence of `DockModel` to `%APPDATA%\CedroModernDock\config.json`.
//!
//! Unknown properties are ignored. A missing, empty, corrupt or `null` file is
//! replaced by a fresh default configuration (which contains only the settings
//! item); `was_default_created` is then true for that load.

use crate::model::DockModel;
use std::fs;
use std::path::{Path, PathBuf};

pub struct ConfigRepository {
    path: PathBuf,
    /// True when the last `load` had to create a fresh default config.
    pub was_default_created: bool,
}

impl ConfigRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        ConfigRepository {
            path: path.into(),
            was_default_created: false,
        }
    }

    pub fn default_location() -> Self {
        Self::new(crate::paths::config_path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&self, model: &DockModel) {
        if let Some(dir) = self.path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = fs::create_dir_all(dir);
            }
        }
        match serde_json::to_string_pretty(model) {
            Ok(json) => {
                if let Err(e) = fs::write(&self.path, json) {
                    eprintln!("Error saving the DockModel: {e}");
                }
            }
            Err(e) => eprintln!("Error serializing the DockModel: {e}"),
        }
    }

    pub fn load(&mut self) -> DockModel {
        self.was_default_created = false;
        let existing = fs::metadata(&self.path).map(|m| m.len() > 0).unwrap_or(false);
        if existing {
            match fs::read_to_string(&self.path) {
                Ok(json) => match serde_json::from_str::<serde_json::Value>(json.trim_start_matches('\u{feff}')) {
                    // Only a JSON object is a configuration; a literal null,
                    // array or scalar is replaced by a fresh default config.
                    Ok(serde_json::Value::Object(map)) => {
                        match serde_json::from_value::<DockModel>(serde_json::Value::Object(map)) {
                            Ok(model) => return model,
                            Err(e) => {
                                eprintln!("Error reading config.json, creating default: {e}");
                                return self.create_and_save_default();
                            }
                        }
                    }
                    Ok(_) => return self.create_and_save_default(),
                    Err(e) => {
                        eprintln!("Error reading config.json, creating default: {e}");
                        return self.create_and_save_default();
                    }
                },
                Err(e) => {
                    eprintln!("Error reading config.json, creating default: {e}");
                    return self.create_and_save_default();
                }
            }
        }
        self.create_and_save_default()
    }

    fn create_and_save_default(&mut self) -> DockModel {
        self.was_default_created = true;
        let mut model = DockModel::default();
        model.load_default_items();
        self.save(&model);
        model
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DockItem, FolderItem, ProgramItem, SettingsItem, SupportedLanguage};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "CedroRustTest_{}_{}_{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saves_and_loads_shortcut_launch_details() {
        let dir = temp_dir("repo");
        let repo_path = dir.join("config.json");
        let mut repo = ConfigRepository::new(&repo_path);
        let mut model = DockModel::default();
        let mut p = ProgramItem::new("Editor", r"C:\tools\Editor.exe");
        p.launch_path = Some(r"C:\tools\Update.exe".into());
        p.arguments = "--profile-directory=\"Profile 2\"".into();
        p.working_directory = Some(r"C:\working folder".into());
        model.add_item(DockItem::Program(p));
        repo.save(&model);
        let loaded = repo.load();
        match &loaded.items[0] {
            DockItem::Program(p) => {
                assert_eq!(p.executable_path(), r"C:\tools\Editor.exe");
                assert_eq!(p.launch_path.as_deref(), Some(r"C:\tools\Update.exe"));
                assert_eq!(p.arguments, "--profile-directory=\"Profile 2\"");
                assert_eq!(p.working_directory.as_deref(), Some(r"C:\working folder"));
            }
            _ => panic!("wrong item type"),
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn first_run_creates_default_with_settings_item_once() {
        let dir = temp_dir("first");
        let path = dir.join("config.json");
        let mut repo = ConfigRepository::new(&path);
        let model = repo.load();
        assert!(repo.was_default_created);
        assert_eq!(model.items.len(), 1);
        assert!(matches!(model.items[0], DockItem::Settings(_)));
        let mut repo2 = ConfigRepository::new(&path);
        repo2.load();
        assert!(!repo2.was_default_created);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_and_null_configs_are_replaced() {
        for (i, content) in ["{ broken", "null", "", "[]"].iter().enumerate() {
            let dir = temp_dir(&format!("corrupt{i}"));
            let path = dir.join("config.json");
            fs::write(&path, content).unwrap();
            let mut repo = ConfigRepository::new(&path);
            let model = repo.load();
            assert!(repo.was_default_created, "content {content:?}");
            assert_eq!(model.items.len(), 1);
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn missing_padding_uses_default_and_preserves_others() {
        let dir = temp_dir("compat");
        let path = dir.join("config.json");
        fs::write(&path, r#"{ "items": [], "iconsSize": 32 }"#).unwrap();
        let mut repo = ConfigRepository::new(&path);
        let model = repo.load();
        assert!(!repo.was_default_created);
        assert_eq!(model.icons_size, 32);
        assert_eq!(model.dock_padding, 10);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn loads_config_without_icons_locked_as_locked() {
        let dir = temp_dir("locked");
        let path = dir.join("config.json");
        fs::write(&path, r#"{ "items": [] }"#).unwrap();
        let mut repo = ConfigRepository::new(&path);
        assert!(repo.load().icons_locked);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn configured_keys_round_trip() {
        let dir = temp_dir("keys");
        let path = dir.join("config.json");
        fs::write(&path, r#"{"autoHide":true,"autoHideDelay":450,"discreetModeOpacity":40}"#).unwrap();
        let mut repo = ConfigRepository::new(&path);
        let mut m = repo.load();
        assert!(m.discreet_mode);
        assert_eq!(m.discreet_mode_delay, 450);
        assert_eq!(m.discreet_mode_opacity, 40);
        m.discreet_mode_delay = 650;
        repo.save(&m);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"autoHide\""));
        assert!(text.contains("\"discreetModeOpacity\""));
        assert_eq!(repo.load().discreet_mode_delay, 650);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn folder_and_separator_items_round_trip() {
        let dir = temp_dir("items");
        let path = dir.join("config.json");
        let mut repo = ConfigRepository::new(&path);
        let mut model = DockModel::default();
        model.icons_locked = false;
        model.language = SupportedLanguage::PtBr;
        model.add_item(DockItem::Folder(FolderItem::new("Projects", r"C:\Projects")));
        model.add_item(DockItem::Separator(Default::default()));
        model.add_item(DockItem::Settings(SettingsItem::default()));
        model.set_dock_position(718.5, 28.2);
        repo.save(&model);
        let loaded = repo.load();
        assert_eq!(loaded.items.len(), 3);
        assert_eq!(loaded.items[0], DockItem::Folder(FolderItem::new("Projects", r"C:\Projects")));
        assert!(loaded.items[1].is_separator());
        assert!(!loaded.icons_locked);
        assert_eq!(loaded.language, SupportedLanguage::PtBr);
        assert_eq!(loaded.dock_position_x, 718.5);
        assert_eq!(loaded.dock_position_y, 28.2);
        let _ = fs::remove_dir_all(dir);
    }
}
