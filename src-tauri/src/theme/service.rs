//! Catalog of dock themes: built-in ones (embedded in the binary) plus
//! third-party themes installed in the user's themes folder. The active theme
//! id lives in `config.json` as `themeId`.

use super::color::ThemeColor;
use super::manifest::*;
use super::parser::{self, is_valid_id, LoadedTheme, ThemeError};
use super::repo::FileSystemThemeRepository;
use crate::model::DockModel;
use std::fs;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// The original Cedro look: every value comes from the user's settings.
pub const DEFAULT_THEME_ID: &str = "cedro";

const AUTHOR_GUIDE: &str = include_str!("../../assets/THEMES.md");

macro_rules! builtin_themes {
    ($( $file:literal ),* $(,)?) => {
        fn builtin_sources() -> Vec<&'static str> {
            vec![ $( include_str!(concat!("../../assets/themes/", $file)), )* ]
        }
    };
}

builtin_themes!(
    "00-cedro.json",
    "01-givre.json",
    "02-ardoise.json",
    "03-cristal.json",
    "04-acrylique.json",
    "05-corail.json",
    "06-hologramme.json",
    "07-braise.json",
    "08-noyer.json",
    "09-velours.json",
    "10-aurore.json",
);

/// Result of deleting a theme from the catalog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeleteOutcome {
    pub deleted: bool,
    /// The deleted theme was active: the caller must switch `themeId` back to Cedro.
    pub reset_active: bool,
}

pub struct ThemeService {
    repository: FileSystemThemeRepository,
    built_in: Vec<LoadedTheme>,
    themes: Vec<LoadedTheme>,
    /// Problems found during the last scan (one line per broken theme).
    pub load_errors: Vec<String>,
}

impl ThemeService {
    pub fn new(repository: FileSystemThemeRepository) -> Self {
        let built_in: Vec<LoadedTheme> = builtin_sources()
            .into_iter()
            .map(|src| parser::parse(src, None, true).expect("built-in theme must be valid"))
            .collect();
        let mut service = ThemeService {
            repository,
            built_in,
            themes: Vec::new(),
            load_errors: Vec::new(),
        };
        service.reload();
        service
    }

    pub fn themes_directory(&self) -> &Path {
        &self.repository.themes_dir
    }

    pub fn themes(&self) -> &[LoadedTheme] {
        &self.themes
    }

    pub fn find(&self, id: &str) -> Option<&LoadedTheme> {
        self.themes.iter().find(|t| t.id().eq_ignore_ascii_case(id))
    }

    /// Active theme for the given `themeId`, falling back to Cedro.
    pub fn active_theme(&self, theme_id: &str) -> LoadedTheme {
        if let Some(t) = self.find(theme_id) {
            return t.clone();
        }
        if let Some(t) = self.find(DEFAULT_THEME_ID) {
            return t.clone();
        }
        self.themes[0].clone()
    }

    pub fn is_reserved(&self, id: &str) -> bool {
        self.built_in.iter().any(|t| t.id().eq_ignore_ascii_case(id))
    }

    /// Rescans the themes folder (e.g. after the user dropped a folder in it).
    pub fn reload(&mut self) {
        let (user, mut errors) = self.repository.load_all();
        let mut list: Vec<LoadedTheme> = self.built_in.clone();
        let mut user: Vec<LoadedTheme> = user;
        user.sort_by(|a, b| a.name().to_lowercase().cmp(&b.name().to_lowercase()));
        for theme in user {
            if list.iter().any(|t| t.id().eq_ignore_ascii_case(theme.id())) {
                errors.push(format!("{}: id '{}' is already used by another theme.", theme.name(), theme.id()));
                continue;
            }
            list.push(theme);
        }
        self.themes = list;
        self.load_errors = errors;
    }

    pub fn install(&mut self, package_path: &Path) -> Result<LoadedTheme, ThemeError> {
        // Built-in ids are reserved: reject before anything is written.
        let installed = self.repository.install(package_path, &|id| self.is_reserved(id))?;
        self.reload();
        Ok(self.find(installed.id()).cloned().unwrap_or(installed))
    }

    pub fn delete(&mut self, id: &str, current_active_id: &str) -> Result<DeleteOutcome, ThemeError> {
        let Some(theme) = self.find(id).cloned() else {
            return Ok(DeleteOutcome::default());
        };
        if theme.is_built_in {
            return Ok(DeleteOutcome::default());
        }
        let was_active = self.active_theme(current_active_id).id().eq_ignore_ascii_case(id);
        let deleted = self.repository.delete(id)?;
        if !deleted {
            return Ok(DeleteOutcome::default());
        }
        self.reload();
        Ok(DeleteOutcome {
            deleted: true,
            reset_active: was_active,
        })
    }

    pub fn export(&self, id: &str, destination_file: &Path) -> Result<(), ThemeError> {
        self.repository.export(id, destination_file)
    }

    /// Writes the theme format guide (THEMES.md) into the themes folder so
    /// authors find the documentation next to their themes.
    pub fn ensure_author_guide(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.repository.themes_dir)?;
        let target = self.repository.themes_dir.join("THEMES.md");
        let needs_write = match fs::read_to_string(&target) {
            Ok(existing) => existing != AUTHOR_GUIDE,
            Err(_) => true,
        };
        if needs_write {
            fs::write(&target, AUTHOR_GUIDE)?;
        }
        Ok(())
    }

    /// Creates an editable theme from the current dock settings and the active
    /// theme, so theme authors start from what they see.
    pub fn create_from_current(
        &mut self,
        name: &str,
        author: Option<&str>,
        model: &DockModel,
        theme_id: &str,
    ) -> Result<LoadedTheme, ThemeError> {
        let active = self.active_theme(theme_id);
        let active_manifest = &active.manifest;
        let base_id = Self::slug(name);
        let mut id = base_id.clone();
        let mut n = 2;
        while self.find(&id).is_some() {
            id = format!("{base_id}-{n}");
            n += 1;
        }

        let color = ThemeColor::try_parse(&model.dock_color_rgb).unwrap_or_else(ThemeColor::black);
        let active_dock = active_manifest.dock.as_ref();
        let owns_background = active_dock
            .map(|d| d.background.is_some() || d.gradient.is_some())
            .unwrap_or(false);

        let background = match active_dock {
            Some(d) if d.gradient.is_none() => Some(d.background.clone().unwrap_or_else(|| color.to_hex())),
            Some(_) => None,
            None => Some(color.to_hex()),
        };
        let opacity = active_dock.and_then(|d| d.opacity).or_else(|| {
            if owns_background {
                None
            } else {
                Some(model.dock_transparency)
            }
        });

        let dock = ThemeDockSection {
            background,
            gradient: active_dock.and_then(|d| d.gradient.clone()),
            gradient_angle: active_dock.and_then(|d| d.gradient_angle),
            opacity,
            corner_radius: Some(active_dock.and_then(|d| d.corner_radius).unwrap_or(model.dock_border_rounding)),
            padding: Some(active_dock.and_then(|d| d.padding).unwrap_or(model.dock_padding)),
            border_color: active_dock.and_then(|d| d.border_color.clone()),
            border_thickness: active_dock.and_then(|d| d.border_thickness),
            highlight: active_dock.and_then(|d| d.highlight.clone()),
            shadow: active_dock.and_then(|d| d.shadow.clone()),
            image: None,
        };

        let manifest = ThemeManifest {
            schema_version: CURRENT_SCHEMA_VERSION,
            id,
            name: name.to_string(),
            author: author.and_then(|a| if a.trim().is_empty() { None } else { Some(a.to_string()) }),
            version: Some("1.0.0".to_string()),
            description: Some(String::new()),
            website: None,
            dock: Some(dock),
            icons: active_manifest.icons.clone(),
            // Image-based parts reference files of the source theme: not copied.
            indicator: if active_manifest.indicator.as_ref().map(|i| i.style.as_deref() == Some("image")).unwrap_or(false) {
                None
            } else {
                active_manifest.indicator.clone()
            },
            separator: if active_manifest.separator.as_ref().map(|s| s.style.as_deref() == Some("image")).unwrap_or(false) {
                None
            } else {
                active_manifest.separator.clone()
            },
            tooltip: active_manifest.tooltip.clone(),
            menu: active_manifest.menu.clone(),
        };
        let saved = self.repository.save(&manifest)?;
        let _ = self.ensure_author_guide();
        self.reload();
        Ok(self.find(saved.id()).cloned().unwrap_or(saved))
    }

    /// Turns a display name into a unique, valid theme id.
    pub fn slug(name: &str) -> String {
        let lowered = name.trim().to_lowercase();
        let mut chars: Vec<char> = Vec::new();
        for ch in lowered.nfd() {
            // Drop non-spacing marks (accents) after canonical decomposition.
            if unicode_normalization::char::canonical_combining_class(ch) != 0 {
                continue;
            }
            if ch.is_ascii_alphanumeric() {
                chars.push(ch);
            } else {
                chars.push('-');
            }
        }
        let s: String = chars.into_iter().collect();
        let mut slug = s
            .split('-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        if slug.len() > 48 {
            slug = slug.chars().take(48).collect::<String>();
            slug = slug.trim_end_matches('-').to_string();
        }
        if is_valid_id(&slug) { slug } else { "my-theme".to_string() }
    }
}

/// Defensive helper: keeps `ThemeManifest` import used in all build profiles.
#[allow(dead_code)]
fn _manifest_marker(_: Option<ThemeManifest>, _: Option<PathBuf>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PositioningMode;
    use std::sync::atomic::{AtomicU32, Ordering};

    const BUILT_IN_IDS: [&str; 11] = [
        "cedro", "givre", "ardoise", "cristal", "acrylique", "corail", "hologramme", "braise",
        "noyer", "velours", "aurore",
    ];

    struct Fixture {
        dir: PathBuf,
        themes_dir: PathBuf,
    }
    impl Fixture {
        fn new(tag: &str) -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "CedroRustThemeTest_{}_{}_{}",
                tag,
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let themes_dir = dir.join("Themes");
            Fixture { dir, themes_dir }
        }
        fn service(&self) -> ThemeService {
            ThemeService::new(FileSystemThemeRepository::new(&self.themes_dir))
        }
        fn make_theme_folder(&self, id: &str, name: &str) -> PathBuf {
            let dir = self.dir.join(format!("src-{}", crate::theme::repo::random_tag()));
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("theme.json"),
                format!("{{ \"id\": \"{id}\", \"name\": \"{name}\", \"dock\": {{ \"background\": \"#336699\" }} }}"),
            )
            .unwrap();
            dir
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn loads_all_builtin_themes_without_warnings_cedro_first() {
        let f = Fixture::new("builtin");
        let service = f.service();
        let themes = service.themes();
        assert_eq!(themes.len(), 11);
        assert_eq!(themes[0].id(), "cedro");
        let mut ids: Vec<&str> = themes.iter().map(|t| t.id()).collect();
        ids.sort();
        let mut expected = BUILT_IN_IDS.to_vec();
        expected.sort();
        assert_eq!(ids, expected);
        for t in themes {
            assert!(t.is_built_in);
            assert!(t.directory.is_none());
            assert!(t.warnings.is_empty(), "{}: {:?}", t.id(), t.warnings);
            assert!(!t.name().trim().is_empty());
        }
        assert!(service.load_errors.is_empty());
        assert_eq!(service.active_theme("cedro").id(), "cedro");
        assert_eq!(service.active_theme("does-not-exist").id(), "cedro");
        assert_eq!(service.find("GIVRE").map(|t| t.id()), Some("givre"));
        assert!(service.find("nope").is_none());
    }

    #[test]
    fn install_adds_user_theme_after_builtins_sorted_by_name() {
        let f = Fixture::new("install");
        let mut service = f.service();
        let installed = service.install(&f.make_theme_folder("zz-first", "Alpha")).unwrap();
        assert_eq!(installed.id(), "zz-first");
        assert!(!installed.is_built_in);
        service.install(&f.make_theme_folder("aa-second", "Beta")).unwrap();
        assert_eq!(service.themes().len(), 13);
        assert_eq!(service.themes()[0].id(), "cedro");
        let user: Vec<&str> = service.themes().iter().filter(|t| !t.is_built_in).map(|t| t.id()).collect();
        assert_eq!(user, vec!["zz-first", "aa-second"]);
    }

    #[test]
    fn builtin_ids_are_reserved_and_impostors_are_reported() {
        let f = Fixture::new("reserved");
        let mut service = f.service();
        for id in ["cedro", "aurore"] {
            assert!(service.install(&f.make_theme_folder(id, "Fake")).is_err());
        }
        assert_eq!(service.themes().len(), 11);
        assert!(!f.themes_dir.exists() || fs::read_dir(&f.themes_dir).unwrap().next().is_none());

        // A user folder that claims a built-in id is reported and skipped.
        let dir = f.themes_dir.join("cedro");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("theme.json"), "{ \"id\": \"cedro\", \"name\": \"Impostor\" }").unwrap();
        let service = f.service();
        assert_eq!(service.themes().len(), 11);
        assert_eq!(service.find("cedro").unwrap().name(), "Cedro");
        assert!(service.find("cedro").unwrap().is_built_in);
        assert!(service.load_errors.iter().any(|e| e.contains("Impostor") && e.contains("cedro")));
    }

    #[test]
    fn delete_active_resets_and_builtins_cannot_be_deleted() {
        let f = Fixture::new("delete");
        let mut service = f.service();
        service.install(&f.make_theme_folder("mine", "Mine")).unwrap();
        let outcome = service.delete("mine", "mine").unwrap();
        assert!(outcome.deleted && outcome.reset_active);
        assert!(service.find("mine").is_none());
        assert!(!f.themes_dir.join("mine").exists());

        service.install(&f.make_theme_folder("other", "Other")).unwrap();
        let outcome = service.delete("other", "givre").unwrap();
        assert!(outcome.deleted && !outcome.reset_active);

        for id in BUILT_IN_IDS {
            assert!(!service.delete(id, "givre").unwrap().deleted);
        }
        assert!(!service.delete("unknown", "givre").unwrap().deleted);
        assert_eq!(service.themes().len(), 11);
    }

    #[test]
    fn renamed_folder_makes_deletion_report_not_deleted_and_keeps_files() {
        let f = Fixture::new("deletefail");
        let mut service = f.service();
        let theme = service.install(&f.make_theme_folder("mine", "Mine")).unwrap();
        fs::rename(theme.directory.unwrap(), f.themes_dir.join("renamed")).unwrap();
        let outcome = service.delete("mine", "mine").unwrap();
        assert!(!outcome.deleted && !outcome.reset_active);
        assert!(f.themes_dir.join("renamed").exists());
    }

    #[test]
    fn slug_cases() {
        for (name, expected) in [
            ("Mon Thème", "mon-theme"),
            ("  Été à Paris !  ", "ete-a-paris"),
            ("Ça_va / Très bien", "ca-va-tres-bien"),
            ("ABC 123", "abc-123"),
            ("Noël--2026", "noel-2026"),
            ("", "my-theme"),
            ("   ", "my-theme"),
            ("!!!", "my-theme"),
            ("x", "my-theme"),
            ("日本語", "my-theme"),
        ] {
            assert_eq!(ThemeService::slug(name), expected, "{name:?}");
        }
        let long = ThemeService::slug(&format!("{} bcd {}", "a".repeat(47), "e".repeat(30)));
        assert_eq!(long, "a".repeat(47));
    }

    #[test]
    fn create_from_current_copies_settings_and_avoids_ids() {
        let f = Fixture::new("create");
        let mut service = f.service();
        let first = service.create_from_current("Mon Thème", Some("Moi"), &DockModel::default(), "cedro").unwrap();
        assert_eq!(first.id(), "mon-theme");
        assert_eq!(first.name(), "Mon Thème");
        assert_eq!(first.manifest.author.as_deref(), Some("Moi"));
        let second = service.create_from_current("Mon Thème", None, &DockModel::default(), "cedro").unwrap();
        assert_eq!(second.id(), "mon-theme-2");
        assert_eq!(second.manifest.author, None);
        assert!(first.warnings.is_empty());
        assert!(f.themes_dir.join("mon-theme").join("theme.json").is_file());
        let third = service.create_from_current("Mon Thème", None, &DockModel::default(), "cedro").unwrap();
        assert_eq!(third.id(), "mon-theme-3");
        let cedro = service.create_from_current("Cedro", None, &DockModel::default(), "cedro").unwrap();
        assert_eq!(cedro.id(), "cedro-2");

        let mut model = DockModel::default();
        model.dock_color_rgb = "10, 20, 30, ".into();
        model.dock_border_rounding = 17;
        model.dock_padding = 6;
        model.dock_transparency = 0.4;
        let copy = service.create_from_current("Copy", None, &model, "cedro").unwrap();
        let d = copy.manifest.dock.unwrap();
        assert_eq!(d.background.as_deref(), Some("#FF0A141E"));
        assert_eq!(d.corner_radius, Some(17));
        assert_eq!(d.padding, Some(6));
        assert_eq!(d.opacity, Some(0.4));
        assert_eq!(copy.manifest.separator.unwrap().style.as_deref(), Some("classic"));
        let _ = PositioningMode::Static;
    }

    #[test]
    fn create_from_current_copies_active_theme_values() {
        let f = Fixture::new("copythemes");
        let mut service = f.service();
        let all: Vec<LoadedTheme> = service.themes().to_vec();
        for source in all {
            let model = DockModel::default();
            let created = service.create_from_current(&format!("From {}", source.id()), None, &model, source.id()).unwrap();
            assert!(created.warnings.is_empty(), "{}: {:?}", source.id(), created.warnings);
            assert_eq!(source.manifest.menu.as_ref().and_then(|m| m.accent.clone()), created.manifest.menu.as_ref().and_then(|m| m.accent.clone()));
            assert_eq!(source.manifest.icons.as_ref().and_then(|i| i.hover_zoom), created.manifest.icons.as_ref().and_then(|i| i.hover_zoom));
            if let Some(g) = source.manifest.dock.as_ref().and_then(|d| d.gradient.clone()) {
                let d = created.manifest.dock.as_ref().unwrap();
                assert_eq!(d.gradient.as_ref(), Some(&g));
                assert_eq!(d.background, None);
            }
            if source.manifest.indicator.as_ref().and_then(|i| i.style.as_deref()) == Some("image") {
                assert!(created.manifest.indicator.is_none());
            }
        }
    }

    #[test]
    fn ensure_author_guide_writes_and_refreshes_themes_md() {
        let f = Fixture::new("guide");
        let service = f.service();
        service.ensure_author_guide().unwrap();
        let guide = f.themes_dir.join("THEMES.md");
        let content = fs::read_to_string(&guide).unwrap();
        assert!(content.to_lowercase().contains("theme"));
        fs::write(&guide, "stale").unwrap();
        service.ensure_author_guide().unwrap();
        assert_eq!(fs::read_to_string(&guide).unwrap(), content);
    }
}
