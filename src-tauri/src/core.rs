//! Shared application core: the persisted `AppModel` (shared settings plus one
//! `DockModel` per dock), localization bundle, theme catalog and every mutation
//! used by the dock windows, the settings window and tests. All mutations
//! persist immediately (like the original services calling `SaveChanges`).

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
    pub config: AppModel,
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
        let mut config = repo.load();
        config.normalize();
        let was_default_created = repo.was_default_created;
        let loc = Localizer::new(config.language);
        let themes = ThemeService::new(FileSystemThemeRepository::new(paths::themes_dir()));
        let icons_cache_dir = paths::icons_cache_dir();
        let _ = std::fs::create_dir_all(&icons_cache_dir);
        AppCore {
            repo,
            config,
            loc,
            themes,
            icons_cache_dir,
            was_default_created,
        }
    }

    /// Builds a core with explicit paths (tests).
    pub fn with_paths(config_path: impl Into<PathBuf>, themes_dir: impl Into<PathBuf>, icons_cache_dir: impl Into<PathBuf>) -> Self {
        let mut repo = ConfigRepository::new(config_path);
        let mut config = repo.load();
        config.normalize();
        let was_default_created = repo.was_default_created;
        let loc = Localizer::new(config.language);
        let themes = ThemeService::new(FileSystemThemeRepository::new(themes_dir));
        AppCore {
            repo,
            config,
            loc,
            themes,
            icons_cache_dir: icons_cache_dir.into(),
            was_default_created,
        }
    }

    pub fn save(&self) {
        self.repo.save(&self.config);
    }

    /// Reloads the configuration, localization bundle and theme catalog from
    /// disk. Used when another process (the settings window) changed them.
    pub fn reload_from_disk(&mut self) {
        let was_default = self.repo.was_default_created;
        self.config = self.repo.load();
        self.config.normalize();
        self.repo.was_default_created = self.repo.was_default_created || was_default;
        self.loc.set_language(self.config.language);
        self.themes.reload();
    }

    // ------------------------------------------------------------------
    // Docks
    // ------------------------------------------------------------------

    pub fn default_dock_id(&self) -> u32 {
        self.config.docks.first().map(|d| d.id).unwrap_or(1)
    }

    pub fn dock(&self, dock_id: u32) -> Option<&DockModel> {
        self.config.dock(dock_id)
    }

    pub fn dock_or_first(&self, dock_id: Option<u32>) -> Option<&DockModel> {
        self.config.dock_or_first(dock_id)
    }

    pub fn dock_mut(&mut self, dock_id: u32) -> Option<&mut DockModel> {
        self.config.dock_mut(dock_id)
    }

    fn update_dock<F: FnOnce(&mut DockModel)>(&mut self, dock_id: u32, f: F) -> bool {
        let found = if let Some(dock) = self.config.dock_mut(dock_id) {
            f(dock);
            true
        } else {
            false
        };
        if found {
            self.save();
        }
        found
    }

    /// Adds a new dock with only the Settings item and returns its id. New
    /// docks cycle through default anchors so they do not sit exactly on top
    /// of the previous dock.
    pub fn add_dock(&mut self) -> u32 {
        let id = self.config.next_dock_id();
        let mut dock = DockModel::default();
        dock.id = id;
        dock.load_default_items();
        match self.config.docks.len() % 4 {
            1 => dock.vertical_anchor = VerticalAnchor::Down,
            2 => dock.horizontal_anchor = HorizontalAnchor::Left,
            3 => dock.horizontal_anchor = HorizontalAnchor::Right,
            _ => {}
        }
        self.config.docks.push(dock);
        self.save();
        id
    }

    /// Removes a dock. The last remaining dock cannot be removed.
    pub fn remove_dock(&mut self, dock_id: u32) -> bool {
        if self.config.docks.len() <= 1 {
            return false;
        }
        let before = self.config.docks.len();
        self.config.docks.retain(|d| d.id != dock_id);
        if self.config.docks.len() == before {
            return false;
        }
        self.save();
        true
    }

    // ------------------------------------------------------------------
    // Appearance (per dock)
    // ------------------------------------------------------------------

    pub fn set_icons_size(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.icons_size = value);
    }
    pub fn set_spacing_between_icons(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.spacing_between_icons = value);
    }
    pub fn dock_transparency_percentage(&self, dock_id: u32) -> i32 {
        self.dock_or_first(Some(dock_id))
            .map(|d| (d.dock_transparency * 100.0) as i32)
            .unwrap_or(30)
    }
    pub fn set_dock_transparency_percentage(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.dock_transparency = value as f64 / 100.0);
    }
    pub fn set_dock_border_rounding(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.dock_border_rounding = value);
    }
    pub fn dock_padding(&self, dock_id: u32) -> i32 {
        self.dock_or_first(Some(dock_id))
            .map(|d| d.dock_padding.clamp(0, MAX_DOCK_PADDING))
            .unwrap_or(10)
    }
    pub fn set_dock_padding(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.dock_padding = value.clamp(0, MAX_DOCK_PADDING));
    }
    pub fn set_dock_color_rgb(&mut self, dock_id: u32, value: impl Into<String>) {
        let value = value.into();
        self.update_dock(dock_id, |d| d.dock_color_rgb = value);
    }
    pub fn set_show_unpinned_running_apps(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.show_unpinned_running_apps = value);
    }
    pub fn set_vertical_dock(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.vertical_dock = value);
    }
    pub fn set_tint_icons(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.tint_icons = value);
    }
    pub fn set_tint_color_rgb(&mut self, dock_id: u32, value: impl Into<String>) {
        let value = value.into();
        self.update_dock(dock_id, |d| d.tint_color_rgb = value);
    }
    pub fn set_icons_locked(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.icons_locked = value);
    }
    pub fn set_discreet_mode(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.discreet_mode = value);
    }
    pub fn set_hide_settings_item(&mut self, dock_id: u32, value: bool) {
        self.update_dock(dock_id, |d| d.hide_settings_item = value);
    }
    pub fn discreet_mode_delay(&self, dock_id: u32) -> i32 {
        self.dock_or_first(Some(dock_id))
            .map(|d| d.discreet_mode_delay.clamp(0, 1000))
            .unwrap_or(300)
    }
    pub fn set_discreet_mode_delay(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.discreet_mode_delay = value.clamp(0, 1000));
    }
    pub fn discreet_mode_opacity(&self, dock_id: u32) -> i32 {
        self.dock_or_first(Some(dock_id))
            .map(|d| d.discreet_mode_opacity.clamp(15, 50))
            .unwrap_or(15)
    }
    pub fn set_discreet_mode_opacity(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.discreet_mode_opacity = value.clamp(15, 50));
    }

    // ------------------------------------------------------------------
    // Positioning (per dock)
    // ------------------------------------------------------------------

    pub fn set_positioning_mode(&mut self, dock_id: u32, mode: PositioningMode) {
        self.update_dock(dock_id, |d| d.positioning_mode = mode);
    }
    pub fn set_vertical_anchor(&mut self, dock_id: u32, anchor: VerticalAnchor) {
        self.update_dock(dock_id, |d| d.vertical_anchor = anchor);
    }
    pub fn set_horizontal_anchor(&mut self, dock_id: u32, anchor: HorizontalAnchor) {
        self.update_dock(dock_id, |d| d.horizontal_anchor = anchor);
    }
    pub fn set_top_spacing(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.top_spacing = value.max(0));
    }
    pub fn set_left_spacing(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.left_spacing = value.max(0));
    }
    pub fn set_right_spacing(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.right_spacing = value.max(0));
    }
    pub fn set_bottom_spacing(&mut self, dock_id: u32, value: i32) {
        self.update_dock(dock_id, |d| d.bottom_spacing = value.max(0));
    }
    pub fn set_dock_position(&mut self, dock_id: u32, x: f64, y: f64) {
        self.update_dock(dock_id, |d| d.set_dock_position(x.round(), y.round()));
    }
    /// Selects the monitor (device name) used by static positioning; `None`
    /// falls back to the primary monitor.
    pub fn set_static_monitor(&mut self, dock_id: u32, device_name: Option<String>) {
        let device_name = device_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.update_dock(dock_id, |d| d.static_monitor = device_name);
    }

    // ------------------------------------------------------------------
    // Language (shared)
    // ------------------------------------------------------------------

    pub fn set_language(&mut self, language: SupportedLanguage) -> bool {
        if language == self.config.language {
            return false;
        }
        self.config.language = language;
        self.save();
        self.loc.set_language(language);
        true
    }

    // ------------------------------------------------------------------
    // Items (per dock)
    // ------------------------------------------------------------------

    pub fn add_item(&mut self, dock_id: u32, item: DockItem) {
        self.update_dock(dock_id, |d| d.add_item(item));
    }
    pub fn insert_item(&mut self, dock_id: u32, index: usize, item: DockItem) {
        self.update_dock(dock_id, |d| d.insert_item(index, item));
    }
    pub fn remove_item(&mut self, dock_id: u32, index: usize) -> bool {
        let removed = if let Some(dock) = self.config.dock_mut(dock_id) {
            if index >= dock.items.len() || dock.items[index].is_settings() {
                false
            } else {
                dock.remove_item(index)
            }
        } else {
            false
        };
        if removed {
            self.save();
        }
        removed
    }
    pub fn swap_items(&mut self, dock_id: u32, a: usize, b: usize) {
        self.update_dock(dock_id, |d| d.swap_items(a, b));
    }
    pub fn move_item_gap(&mut self, dock_id: u32, from_index: usize, to_gap_index: usize) {
        self.update_dock(dock_id, |d| d.move_item(from_index, to_gap_index));
    }
    pub fn save_item_changes(&self) {
        self.save();
    }

    // ------------------------------------------------------------------
    // Themes (shared)
    // ------------------------------------------------------------------

    pub fn theme_id(&self) -> &str {
        &self.config.theme_id
    }

    pub fn active_theme(&self) -> LoadedTheme {
        self.themes.active_theme(&self.config.theme_id)
    }

    pub fn surface_for(&self, model: &DockModel) -> DockSurface {
        theme_render::build_surface(&self.active_theme(), model)
    }

    pub fn surface(&self, dock_id: u32) -> DockSurface {
        match self.dock_or_first(Some(dock_id)) {
            Some(dock) => self.surface_for(dock),
            None => theme_render::build_surface(&self.active_theme(), &DockModel::default()),
        }
    }

    pub fn item_style(&self) -> ItemVisualStyle {
        theme_render::build_item_style(&self.active_theme())
    }

    pub fn popup_theme(&self) -> PopupTheme {
        theme_render::build_popup_theme(&self.active_theme())
    }

    /// Sets the active theme (persisted, shared by all docks). Unknown ids are ignored.
    pub fn set_active_theme(&mut self, id: &str) -> bool {
        if self.themes.find(id).is_none() {
            return false;
        }
        self.config.theme_id = id.to_string();
        self.save();
        true
    }

    /// Installs a theme package and activates it (shared by all docks).
    pub fn install_theme(&mut self, package_path: &Path) -> Result<LoadedTheme, ThemeError> {
        let theme = self.themes.install(package_path)?;
        self.config.theme_id = theme.id().to_string();
        self.save();
        Ok(theme)
    }

    pub fn delete_theme(&mut self, id: &str) -> Result<ThemeDeleteOutcome, ThemeError> {
        let outcome = self.themes.delete(id, &self.config.theme_id)?;
        if !outcome.deleted {
            return Ok(ThemeDeleteOutcome::Unavailable);
        }
        if outcome.reset_active {
            self.config.theme_id = crate::theme::service::DEFAULT_THEME_ID.to_string();
            self.save();
        }
        Ok(ThemeDeleteOutcome::Deleted {
            reset_to_default: outcome.reset_active,
        })
    }

    pub fn export_theme(&self, id: &str, destination: &Path) -> Result<(), ThemeError> {
        self.themes.export(id, destination)
    }

    /// Creates a theme from the selected dock's current look and the active theme.
    pub fn create_theme_from_current(&mut self, dock_id: u32, name: &str) -> Result<LoadedTheme, ThemeError> {
        // No author: the Windows account name must not end up in shared themes.
        let model = self.dock_or_first(Some(dock_id)).cloned().unwrap_or_default();
        let theme_id = self.config.theme_id.clone();
        let theme = self.themes.create_from_current(name, None, &model, &theme_id)?;
        self.config.theme_id = theme.id().to_string();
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

    fn first_id(core: &AppCore) -> u32 {
        core.config.docks[0].id
    }

    #[test]
    fn first_run_creates_default_config_with_settings_item() {
        let (core, dir) = temp_core("first");
        assert!(core.was_default_created);
        assert_eq!(core.config.docks.len(), 1);
        assert_eq!(core.config.docks[0].items.len(), 1);
        assert!(core.config.docks[0].items[0].is_settings());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn padding_is_clamped_on_read_and_write() {
        let (mut core, dir) = temp_core("pad");
        let id = first_id(&core);
        assert_eq!(core.dock_padding(id), 10);
        core.set_dock_padding(id, 4);
        assert_eq!(core.dock_padding(id), 4);
        core.set_dock_padding(id, -5);
        assert_eq!(core.dock_padding(id), 0);
        core.set_dock_padding(id, 50);
        assert_eq!(core.dock_padding(id), 30);
        core.dock_mut(id).unwrap().dock_padding = -20;
        assert_eq!(core.dock_padding(id), 0);
        core.dock_mut(id).unwrap().dock_padding = 500;
        assert_eq!(core.dock_padding(id), 30);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn discreet_mode_settings_clamp_and_persist() {
        let (mut core, dir) = temp_core("discreet");
        let id = first_id(&core);
        assert!(!core.dock(id).unwrap().discreet_mode);
        assert_eq!(core.discreet_mode_delay(id), 300);
        assert_eq!(core.discreet_mode_opacity(id), 15);
        core.set_discreet_mode(id, true);
        core.set_discreet_mode_delay(id, -1);
        assert_eq!(core.discreet_mode_delay(id), 0);
        core.set_discreet_mode_delay(id, 450);
        assert_eq!(core.dock(id).unwrap().discreet_mode_delay, 450);
        core.set_discreet_mode_delay(id, 2000);
        assert_eq!(core.discreet_mode_delay(id), 1000);
        core.set_discreet_mode_opacity(id, 0);
        assert_eq!(core.dock(id).unwrap().discreet_mode_opacity, 15);
        core.set_discreet_mode_opacity(id, 45);
        assert_eq!(core.dock(id).unwrap().discreet_mode_opacity, 45);
        core.set_discreet_mode_opacity(id, 100);
        assert_eq!(core.discreet_mode_opacity(id), 50);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        let d = reloaded.dock(id).unwrap();
        assert!(d.discreet_mode);
        assert_eq!(d.discreet_mode_delay, 1000);
        assert_eq!(d.discreet_mode_opacity, 50);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn item_operations_guard_settings_item_and_persist() {
        let (mut core, dir) = temp_core("items");
        let id = first_id(&core);
        core.add_item(id, DockItem::Program(ProgramItem::new("A", r"C:\tools\a.exe")));
        core.add_item(id, DockItem::Program(ProgramItem::new("B", r"C:\tools\b.exe")));
        assert!(core.dock(id).unwrap().items[0].is_settings());
        assert!(!core.remove_item(id, 0));
        assert!(core.remove_item(id, 1));
        assert_eq!(core.dock(id).unwrap().items.len(), 2);
        core.insert_item(id, usize::MAX, DockItem::Separator(Default::default()));
        assert!(core.dock(id).unwrap().items.last().unwrap().is_separator());
        core.move_item_gap(id, 0, 99);
        assert!(core.dock(id).unwrap().items.last().unwrap().is_settings());
        // Hidden swap semantics are stable.
        core.swap_items(id, 0, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn language_change_persists_and_updates_localizer() {
        let (mut core, dir) = temp_core("lang");
        assert!(!core.set_language(SupportedLanguage::EnUs));
        assert!(core.set_language(SupportedLanguage::PtBr));
        assert_eq!(core.loc.text("settings.window.title"), "Configurações");
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert_eq!(reloaded.config.language, SupportedLanguage::PtBr);
        assert!(!reloaded.loc.text("settings.window.title").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_apply_install_delete_flow() {
        let (mut core, dir) = temp_core("themes");
        let id = first_id(&core);
        assert!(core.set_active_theme("givre"));
        assert!(!core.set_active_theme("missing"));
        assert_eq!(core.config.theme_id, "givre");
        assert_eq!(core.active_theme().id(), "givre");

        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("theme.json"), r#"{ "id": "mine", "name": "Mine" }"#).unwrap();
        let installed = core.install_theme(&src).unwrap();
        assert_eq!(installed.id(), "mine");
        assert_eq!(core.config.theme_id, "mine");
        let created = core.create_theme_from_current(id, "Mon Thème").unwrap();
        assert_eq!(created.id(), "mon-theme");
        assert_eq!(core.config.theme_id, "mon-theme");
        // Deleting the active theme resets to cedro.
        let outcome = core.delete_theme("mon-theme").unwrap();
        assert_eq!(outcome, ThemeDeleteOutcome::Deleted { reset_to_default: true });
        assert_eq!(core.config.theme_id, "cedro");
        assert_eq!(core.delete_theme("cedro").unwrap(), ThemeDeleteOutcome::Unavailable);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn static_monitor_and_hidden_settings_item_persist() {
        let (mut core, dir) = temp_core("monitor");
        let id = first_id(&core);
        core.set_static_monitor(id, Some(r"  \\.\DISPLAY2  ".into()));
        assert_eq!(core.dock(id).unwrap().static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        core.set_hide_settings_item(id, true);
        assert!(core.dock(id).unwrap().hide_settings_item);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        let d = reloaded.dock(id).unwrap();
        assert_eq!(d.static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        assert!(d.hide_settings_item);
        core.set_static_monitor(id, Some("   ".into()));
        assert_eq!(core.dock(id).unwrap().static_monitor, None);
        core.set_hide_settings_item(id, false);
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        let d = reloaded.dock(id).unwrap();
        assert_eq!(d.static_monitor, None);
        assert!(!d.hide_settings_item);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn multiple_docks_keep_items_appearance_positioning_and_behavior_separate() {
        let (mut core, dir) = temp_core("multi");
        let first = first_id(&core);
        let second = core.add_dock();
        assert_ne!(first, second);
        assert_eq!(core.config.docks.len(), 2);
        assert_eq!(core.dock(second).unwrap().items.len(), 1);
        assert!(core.dock(second).unwrap().items[0].is_settings());

        // Items.
        core.add_item(first, DockItem::Program(ProgramItem::new("A", "a.exe")));
        core.add_item(second, DockItem::Folder(FolderItem::new("B", "b")));
        assert_eq!(core.dock(first).unwrap().items.len(), 2);
        assert_eq!(core.dock(second).unwrap().items.len(), 2);

        // Appearance.
        core.set_icons_size(first, 32);
        core.set_icons_size(second, 56);
        core.set_dock_padding(first, 4);
        core.set_dock_padding(second, 18);
        core.set_dock_transparency_percentage(first, 10);
        core.set_dock_transparency_percentage(second, 80);
        core.set_vertical_dock(second, true);
        core.set_show_unpinned_running_apps(second, false);
        core.set_hide_settings_item(second, true);

        // Positioning.
        core.set_positioning_mode(second, PositioningMode::Dynamic);
        core.set_dock_position(second, 111.0, 222.0);
        core.set_static_monitor(second, Some(r"\\.\DISPLAY2".into()));
        core.set_vertical_anchor(second, VerticalAnchor::Down);

        // Shared language and theme affect everyone.
        core.set_language(SupportedLanguage::FrFr);
        core.set_active_theme("givre");

        let d1 = core.dock(first).unwrap();
        let d2 = core.dock(second).unwrap();
        assert_eq!(d1.icons_size, 32);
        assert_eq!(d2.icons_size, 56);
        assert_eq!(d1.dock_padding, 4);
        assert_eq!(d2.dock_padding, 18);
        assert_eq!(core.dock_transparency_percentage(first), 10);
        assert_eq!(core.dock_transparency_percentage(second), 80);
        assert!(!d1.vertical_dock && d2.vertical_dock);
        assert!(!d1.hide_settings_item && d2.hide_settings_item);
        assert_eq!(d1.positioning_mode, PositioningMode::Static);
        assert_eq!(d2.positioning_mode, PositioningMode::Dynamic);
        assert_eq!((d2.dock_position_x, d2.dock_position_y), (111.0, 222.0));
        assert_eq!(d2.static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        assert_eq!(core.config.language, SupportedLanguage::FrFr);
        assert_eq!(core.active_theme().id(), "givre");

        // Reload keeps both docks independent.
        let reloaded = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        assert_eq!(reloaded.config.docks.len(), 2);
        assert_eq!(reloaded.dock(first).unwrap().icons_size, 32);
        assert_eq!(reloaded.dock(second).unwrap().icons_size, 56);
        assert_eq!(reloaded.dock(first).unwrap().items.len(), 2);
        assert_eq!(reloaded.dock(second).unwrap().items.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn remove_dock_keeps_last_dock() {
        let (mut core, dir) = temp_core("remove");
        let first = first_id(&core);
        assert!(!core.remove_dock(first));
        let second = core.add_dock();
        assert!(core.remove_dock(first));
        assert_eq!(core.config.docks.len(), 1);
        assert_eq!(core.config.docks[0].id, second);
        assert!(!core.remove_dock(second));
        assert!(!core.remove_dock(9999));
        let _ = std::fs::remove_dir_all(dir);
    }
}
