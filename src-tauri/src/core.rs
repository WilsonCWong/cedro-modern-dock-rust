//! Shared application core: the persisted `DockModel`, localization bundle,
//! theme catalog and every mutation used by the dock window, the settings
//! window and tests. All mutations persist immediately (like the original
//! services calling `SaveChanges`).

use crate::config::ConfigRepository;
use crate::localization::Localizer;
use crate::model::*;
use crate::paths;
use crate::theme::{FileSystemThemeRepository, LoadedTheme, ThemeError, ThemeService};
use crate::theme_render::{self, DockSurface, ItemVisualStyle, PopupTheme};
use std::path::{Path, PathBuf};

pub const MAX_DOCK_PADDING: i32 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeDeleteOutcome {
    Deleted { reset_to_default: bool },
    Unavailable,
}

pub struct AppCore {
    pub repo: ConfigRepository,
    pub model: DockModel,
    pub loc: Localizer,
    pub themes: ThemeService,
    pub icons_cache_dir: PathBuf,
    /// True when loading created a fresh default configuration (first run).
    pub was_default_created: bool,
}

impl AppCore {
    /// Loads the real user configuration from `%APPDATA%\CedroModernDock`.
    pub fn load_default() -> Self {
        let mut repo = ConfigRepository::default_location();
        let model = repo.load();
        let was_default_created = repo.was_default_created;
        let loc = Localizer::new(model.language);
        let themes = ThemeService::new(FileSystemThemeRepository::new(paths::themes_dir()));
        let icons_cache_dir = paths::icons_cache_dir();
        let _ = std::fs::create_dir_all(&icons_cache_dir);
        AppCore {
            repo,
            model,
            loc,
            themes,
            icons_cache_dir,
            was_default_created,
        }
    }

    /// Builds a core with explicit paths (tests).
    pub fn with_paths(config_path: impl Into<PathBuf>, themes_dir: impl Into<PathBuf>, icons_cache_dir: impl Into<PathBuf>) -> Self {
        let mut repo = ConfigRepository::new(config_path);
        let model = repo.load();
        let was_default_created = repo.was_default_created;
        let loc = Localizer::new(model.language);
        let themes = ThemeService::new(FileSystemThemeRepository::new(themes_dir));
        AppCore {
            repo,
            model,
            loc,
            themes,
            icons_cache_dir: icons_cache_dir.into(),
            was_default_created,
        }
    }

    pub fn save(&self) {
        self.repo.save(&self.model);
    }

    /// Reloads the configuration, localization bundle and theme catalog from
    /// disk. Used when another process (the settings window) changed them.
    pub fn reload_from_disk(&mut self) {
        let was_default = self.repo.was_default_created;
        self.model = self.repo.load();
        self.repo.was_default_created = self.repo.was_default_created || was_default;
        self.loc.set_language(self.model.language);
        self.themes.reload();
    }

    // ------------------------------------------------------------------
    // Appearance
    // ------------------------------------------------------------------

    pub fn set_icons_size(&mut self, value: i32) {
        self.model.icons_size = value;
        self.save();
    }
    pub fn set_spacing_between_icons(&mut self, value: i32) {
        self.model.spacing_between_icons = value;
        self.save();
    }
    pub fn dock_transparency_percentage(&self) -> i32 {
        (self.model.dock_transparency * 100.0) as i32
    }
    pub fn set_dock_transparency_percentage(&mut self, value: i32) {
        self.model.dock_transparency = value as f64 / 100.0;
        self.save();
    }
    pub fn set_dock_border_rounding(&mut self, value: i32) {
        self.model.dock_border_rounding = value;
        self.save();
    }
    pub fn dock_padding(&self) -> i32 {
        self.model.dock_padding.clamp(0, MAX_DOCK_PADDING)
    }
    pub fn set_dock_padding(&mut self, value: i32) {
        self.model.dock_padding = value.clamp(0, MAX_DOCK_PADDING);
        self.save();
    }
    pub fn set_dock_color_rgb(&mut self, value: impl Into<String>) {
        self.model.dock_color_rgb = value.into();
        self.save();
    }
    pub fn set_show_unpinned_running_apps(&mut self, value: bool) {
        self.model.show_unpinned_running_apps = value;
        self.save();
    }
    pub fn set_vertical_dock(&mut self, value: bool) {
        self.model.vertical_dock = value;
        self.save();
    }
    pub fn set_tint_icons(&mut self, value: bool) {
        self.model.tint_icons = value;
        self.save();
    }
    pub fn set_tint_color_rgb(&mut self, value: impl Into<String>) {
        self.model.tint_color_rgb = value.into();
        self.save();
    }
    pub fn set_icons_locked(&mut self, value: bool) {
        self.model.icons_locked = value;
        self.save();
    }
    pub fn set_discreet_mode(&mut self, value: bool) {
        self.model.discreet_mode = value;
        self.save();
    }
    pub fn set_hide_settings_item(&mut self, value: bool) {
        self.model.hide_settings_item = value;
        self.save();
    }
    pub fn discreet_mode_delay(&self) -> i32 {
        self.model.discreet_mode_delay.clamp(0, 1000)
    }
    pub fn set_discreet_mode_delay(&mut self, value: i32) {
        self.model.discreet_mode_delay = value.clamp(0, 1000);
        self.save();
    }
    pub fn discreet_mode_opacity(&self) -> i32 {
        self.model.discreet_mode_opacity.clamp(15, 50)
    }
    pub fn set_discreet_mode_opacity(&mut self, value: i32) {
        self.model.discreet_mode_opacity = value.clamp(15, 50);
        self.save();
    }

    // ------------------------------------------------------------------
    // Positioning
    // ------------------------------------------------------------------

    pub fn set_positioning_mode(&mut self, mode: PositioningMode) {
        self.model.positioning_mode = mode;
        self.save();
    }
    pub fn set_vertical_anchor(&mut self, anchor: VerticalAnchor) {
        self.model.vertical_anchor = anchor;
        self.save();
    }
    pub fn set_horizontal_anchor(&mut self, anchor: HorizontalAnchor) {
        self.model.horizontal_anchor = anchor;
        self.save();
    }
    pub fn set_top_spacing(&mut self, value: i32) {
        self.model.top_spacing = value.max(0);
        self.save();
    }
    pub fn set_left_spacing(&mut self, value: i32) {
        self.model.left_spacing = value.max(0);
        self.save();
    }
    pub fn set_right_spacing(&mut self, value: i32) {
        self.model.right_spacing = value.max(0);
        self.save();
    }
    pub fn set_bottom_spacing(&mut self, value: i32) {
        self.model.bottom_spacing = value.max(0);
        self.save();
    }
    pub fn set_dock_position(&mut self, x: f64, y: f64) {
        self.model.dock_position_x = x.round();
        self.model.dock_position_y = y.round();
        self.save();
    }
    /// Selects the monitor (device name) used by static positioning; `None`
    /// falls back to the primary monitor.
    pub fn set_static_monitor(&mut self, device_name: Option<String>) {
        self.model.static_monitor = device_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.save();
    }

    // ------------------------------------------------------------------
    // Language
    // ------------------------------------------------------------------

    pub fn set_language(&mut self, language: SupportedLanguage) -> bool {
        if language == self.model.language {
            return false;
        }
        self.model.language = language;
        self.save();
        self.loc.set_language(language);
        true
    }

    // ------------------------------------------------------------------
    // Items
    // ------------------------------------------------------------------

    pub fn add_item(&mut self, item: DockItem) {
        self.model.add_item(item);
        self.save();
    }
    pub fn insert_item(&mut self, index: usize, item: DockItem) {
        self.model.insert_item(index, item);
        self.save();
    }
    pub fn remove_item(&mut self, index: usize) -> bool {
        if index >= self.model.items.len() || self.model.items[index].is_settings() {
            return false;
        }
        self.model.remove_item(index);
        self.save();
        true
    }
    pub fn swap_items(&mut self, a: usize, b: usize) {
        self.model.swap_items(a, b);
        self.save();
    }
    pub fn move_item_gap(&mut self, from_index: usize, to_gap_index: usize) {
        self.model.move_item(from_index, to_gap_index);
        self.save();
    }
    pub fn save_item_changes(&self) {
        self.save();
    }

    // ------------------------------------------------------------------
    // Themes
    // ------------------------------------------------------------------

    pub fn active_theme(&self) -> LoadedTheme {
        self.themes.active_theme(&self.model.theme_id)
    }

    pub fn surface(&self) -> DockSurface {
        theme_render::build_surface(&self.active_theme(), &self.model)
    }

    pub fn item_style(&self) -> ItemVisualStyle {
        theme_render::build_item_style(&self.active_theme())
    }

    pub fn popup_theme(&self) -> PopupTheme {
        theme_render::build_popup_theme(&self.active_theme())
    }

    /// Sets the active theme (persisted). Unknown ids are ignored.
    pub fn set_active_theme(&mut self, id: &str) -> bool {
        if self.themes.find(id).is_none() {
            return false;
        }
        self.model.theme_id = id.to_string();
        self.save();
        true
    }

    /// Installs a theme package and activates it.
    pub fn install_theme(&mut self, package_path: &Path) -> Result<LoadedTheme, ThemeError> {
        let theme = self.themes.install(package_path)?;
        self.model.theme_id = theme.id().to_string();
        self.save();
        Ok(theme)
    }

    pub fn delete_theme(&mut self, id: &str) -> Result<ThemeDeleteOutcome, ThemeError> {
        let outcome = self.themes.delete(id, &self.model.theme_id)?;
        if !outcome.deleted {
            return Ok(ThemeDeleteOutcome::Unavailable);
        }
        if outcome.reset_active {
            self.model.theme_id = crate::theme::service::DEFAULT_THEME_ID.to_string();
            self.save();
        }
        Ok(ThemeDeleteOutcome::Deleted {
            reset_to_default: outcome.reset_active,
        })
    }

    pub fn export_theme(&self, id: &str, destination: &Path) -> Result<(), ThemeError> {
        self.themes.export(id, destination)
    }

    pub fn create_theme_from_current(&mut self, name: &str) -> Result<LoadedTheme, ThemeError> {
        // No author: the Windows account name must not end up in shared themes.
        let theme = self.themes.create_from_current(name, None, &self.model)?;
        self.model.theme_id = theme.id().to_string();
        self.save();
        Ok(theme)
    }

    pub fn reload_themes(&mut self) {
        self.themes.reload();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_core(tag: &str) -> (AppCore, PathBuf) {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "CedroRustCoreTest_{}_{}_{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let core = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        (core, dir)
    }

    #[test]
    fn first_run_creates_default_config_with_settings_item() {
        let (core, dir) = temp_core("first");
        assert!(core.was_default_created);
        assert_eq!(core.model.items.len(), 1);
        assert!(core.model.items[0].is_settings());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn padding_is_clamped_on_read_and_write() {
        let (mut core, dir) = temp_core("pad");
        assert_eq!(core.dock_padding(), 10);
        core.set_dock_padding(4);
        assert_eq!(core.dock_padding(), 4);
        core.set_dock_padding(-5);
        assert_eq!(core.dock_padding(), 0);
        core.set_dock_padding(50);
        assert_eq!(core.dock_padding(), 30);
        core.model.dock_padding = -20;
        assert_eq!(core.dock_padding(), 0);
        core.model.dock_padding = 500;
        assert_eq!(core.dock_padding(), 30);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn discreet_mode_settings_clamp_and_persist() {
        let (mut core, dir) = temp_core("discreet");
        assert!(!core.model.discreet_mode);
        assert_eq!(core.discreet_mode_delay(), 300);
        assert_eq!(core.discreet_mode_opacity(), 15);
        core.set_discreet_mode(true);
        core.set_discreet_mode_delay(-1);
        assert_eq!(core.discreet_mode_delay(), 0);
        core.set_discreet_mode_delay(450);
        assert_eq!(core.model.discreet_mode_delay, 450);
        core.set_discreet_mode_delay(2000);
        assert_eq!(core.discreet_mode_delay(), 1000);
        core.set_discreet_mode_opacity(0);
        assert_eq!(core.model.discreet_mode_opacity, 15);
        core.set_discreet_mode_opacity(45);
        assert_eq!(core.model.discreet_mode_opacity, 45);
        core.set_discreet_mode_opacity(100);
        assert_eq!(core.discreet_mode_opacity(), 50);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert!(reloaded.model.discreet_mode);
        assert_eq!(reloaded.model.discreet_mode_delay, 1000);
        assert_eq!(reloaded.model.discreet_mode_opacity, 50);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn item_operations_guard_settings_item_and_persist() {
        let (mut core, dir) = temp_core("items");
        core.add_item(DockItem::Program(ProgramItem::new("A", r"C:\tools\a.exe")));
        core.add_item(DockItem::Program(ProgramItem::new("B", r"C:\tools\b.exe")));
        assert!(core.model.items[0].is_settings());
        assert!(!core.remove_item(0));
        assert!(core.remove_item(1));
        assert_eq!(core.model.items.len(), 2);
        core.insert_item(usize::MAX, DockItem::Separator(Default::default()));
        assert!(core.model.items.last().unwrap().is_separator());
        core.move_item_gap(0, 99);
        assert!(core.model.items.last().unwrap().is_settings());
        // Hidden swap semantics are stable.
        core.swap_items(0, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn language_change_persists_and_updates_localizer() {
        let (mut core, dir) = temp_core("lang");
        assert!(!core.set_language(SupportedLanguage::EnUs));
        assert!(core.set_language(SupportedLanguage::PtBr));
        assert_eq!(core.loc.text("settings.window.title"), "Configurações");
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert_eq!(reloaded.model.language, SupportedLanguage::PtBr);
        assert!(!reloaded.loc.text("settings.window.title").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_apply_install_delete_flow() {
        let (mut core, dir) = temp_core("themes");
        assert!(core.set_active_theme("givre"));
        assert!(!core.set_active_theme("missing"));
        assert_eq!(core.model.theme_id, "givre");
        assert_eq!(core.active_theme().id(), "givre");

        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("theme.json"), r#"{ "id": "mine", "name": "Mine" }"#).unwrap();
        let installed = core.install_theme(&src).unwrap();
        assert_eq!(installed.id(), "mine");
        assert_eq!(core.model.theme_id, "mine");
        let created = core.create_theme_from_current("Mon Thème").unwrap();
        assert_eq!(created.id(), "mon-theme");
        assert_eq!(core.model.theme_id, "mon-theme");
        // Deleting the active theme resets to cedro.
        let outcome = core.delete_theme("mon-theme").unwrap();
        assert_eq!(outcome, ThemeDeleteOutcome::Deleted { reset_to_default: true });
        assert_eq!(core.model.theme_id, "cedro");
        assert_eq!(core.delete_theme("cedro").unwrap(), ThemeDeleteOutcome::Unavailable);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn static_monitor_and_hidden_settings_item_persist() {
        let (mut core, dir) = temp_core("monitor");
        core.set_static_monitor(Some(r"  \\.\DISPLAY2  ".into()));
        assert_eq!(core.model.static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        core.set_hide_settings_item(true);
        assert!(core.model.hide_settings_item);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert_eq!(reloaded.model.static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        assert!(reloaded.model.hide_settings_item);
        core.set_static_monitor(Some("   ".into()));
        assert_eq!(core.model.static_monitor, None);
        core.set_hide_settings_item(false);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert_eq!(reloaded.model.static_monitor, None);
        assert!(!reloaded.model.hide_settings_item);
        let _ = std::fs::remove_dir_all(dir);
    }
}
