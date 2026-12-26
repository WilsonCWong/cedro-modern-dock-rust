//! Parses and validates `theme.json`. Invalid optional values are dropped with
//! a warning (the theme still loads); missing id/name or broken JSON reject it.
//! Numeric values are clamped to ranges the dock can render sensibly.
//!
//! Error and warning texts mirror the original .NET implementation so the
//! gallery and tests show the same messages.

use super::color::ThemeColor;
use super::json::{self, Json};
use super::manifest::*;
use std::fmt;
use std::path::{Path, PathBuf};

/// Raised when a theme package or manifest is invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeError(pub String);

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ThemeError {}

pub const MANIFEST_FILE_NAME: &str = "theme.json";

const IMAGE_EXTENSIONS: &[&str] = &[".png", ".jpg", ".jpeg", ".bmp", ".webp", ".gif"];
pub const INDICATOR_STYLES: &[&str] = &["dot", "line", "pill", "glow", "image", "none"];
pub const SEPARATOR_STYLES: &[&str] = &["classic", "line", "dots", "image", "space"];

/// A validated theme ready to be rendered.
#[derive(Clone, Debug)]
pub struct LoadedTheme {
    pub manifest: ThemeManifest,
    /// Theme folder (None for built-in themes): image paths resolve against it.
    pub directory: Option<PathBuf>,
    pub is_built_in: bool,
    /// Non-fatal problems (ignored values) found while loading.
    pub warnings: Vec<String>,
}

impl LoadedTheme {
    pub fn id(&self) -> &str {
        &self.manifest.id
    }
    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    /// Absolute path of a file referenced by the theme, or None when the theme
    /// is built-in, the path is unsafe (absolute, escapes the folder) or the
    /// file is missing.
    pub fn resolve_file(&self, relative: Option<&str>) -> Option<PathBuf> {
        let dir = self.directory.as_ref()?;
        let rel = relative?;
        if rel.trim().is_empty() || !is_safe_relative_path(rel) {
            return None;
        }
        let root = std::fs::canonicalize(dir).ok()?;
        let candidate = dir.join(rel.replace('/', "\\"));
        if !candidate.is_file() {
            return None;
        }
        let full = std::fs::canonicalize(&candidate).ok()?;
        if full.starts_with(&root) {
            Some(full)
        } else {
            None
        }
    }
}

pub fn is_valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() < 2 || bytes.len() > 64 {
        return false;
    }
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return false;
    }
    if !bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
    {
        return false;
    }
    !id.ends_with('.')
}

/// Validates a theme-relative path consistently with Windows file names:
/// no absolute paths or drive letters, no control characters, none of
/// `< > : " | ? *`, and no empty or dot/space-terminated segments (which also
/// excludes `.` and `..`).
pub fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let bytes = path.as_bytes();
    // Path.IsPathRooted equivalent
    if path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    if bytes.len() >= 2 && bytes[1] == b':' {
        return false;
    }
    if path
        .chars()
        .any(|c| (c as u32) < 0x20 || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return false;
    }
    path.replace('\\', "/")
        .split('/')
        .all(|s| !s.is_empty() && !s.ends_with('.') && !s.ends_with(' '))
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

// ---------------------------------------------------------------------------
// Typed JSON extraction
// ---------------------------------------------------------------------------

fn get_last<'a>(fields: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    fields
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

fn invalid(detail: impl AsRef<str>) -> ThemeError {
    ThemeError(format!("theme.json is not valid JSON: {}", detail.as_ref()))
}

fn as_string(value: &Json, name: &str) -> Result<String, ThemeError> {
    match value {
        Json::String(s) => Ok(s.clone()),
        other => Err(invalid(format!("'{name}' must be a string, found {}", other.type_name()))),
    }
}

/// String property where JSON null is accepted (maps to None).
fn opt_string(fields: &[(String, Json)], name: &str) -> Result<Option<String>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => Ok(Some(as_string(v, name)?)),
    }
}

/// Non-nullable string property: missing or null both map to "".
fn plain_string(fields: &[(String, Json)], name: &str) -> Result<String, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(String::new()),
        Some(v) => as_string(v, name),
    }
}

fn opt_f64(fields: &[(String, Json)], name: &str) -> Result<Option<f64>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Number { value, .. }) => Ok(Some(*value)),
        Some(other) => Err(invalid(format!(
            "'{name}' must be a number, found {}",
            other.type_name()
        ))),
    }
}

fn opt_i32(fields: &[(String, Json)], name: &str) -> Result<Option<i32>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Number { value, is_int }) => {
            if !*is_int && value.fract() != 0.0 {
                return Err(invalid(format!("'{name}' must be an integer, found {value}")));
            }
            if *value < i32::MIN as f64 || *value > i32::MAX as f64 {
                return Err(invalid(format!("'{name}' is out of range")));
            }
            Ok(Some(*value as i32))
        }
        Some(other) => Err(invalid(format!(
            "'{name}' must be an integer, found {}",
            other.type_name()
        ))),
    }
}

fn opt_string_list(fields: &[(String, Json)], name: &str) -> Result<Option<Vec<Option<String>>>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Json::Null => out.push(None),
                    Json::String(s) => out.push(Some(s.clone())),
                    other => {
                        return Err(invalid(format!(
                            "'{name}' items must be strings, found {}",
                            other.type_name()
                        )));
                    }
                }
            }
            Ok(Some(out))
        }
        Some(other) => Err(invalid(format!("'{name}' must be an array, found {}", other.type_name()))),
    }
}

fn opt_f64_list(fields: &[(String, Json)], name: &str) -> Result<Option<Vec<f64>>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Json::Number { value, .. } => out.push(*value),
                    other => {
                        return Err(invalid(format!(
                            "'{name}' items must be numbers, found {}",
                            other.type_name()
                        )));
                    }
                }
            }
            Ok(Some(out))
        }
        Some(other) => Err(invalid(format!("'{name}' must be an array, found {}", other.type_name()))),
    }
}

/// An optional object-valued section (null or missing -> None).
fn section_fields<'a>(fields: &'a [(String, Json)], name: &str) -> Result<Option<&'a [(String, Json)]>, ThemeError> {
    match get_last(fields, name) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Object(obj)) => Ok(Some(obj.as_slice())),
        Some(other) => Err(invalid(format!(
            "'{name}' must be an object, found {}",
            other.type_name()
        ))),
    }
}

// ---------------------------------------------------------------------------
// Parse
// ---------------------------------------------------------------------------

pub fn parse(json_text: &str, directory: Option<&Path>, is_built_in: bool) -> Result<LoadedTheme, ThemeError> {
    let root = json::parse(json_text).map_err(|e| ThemeError(format!("theme.json is not valid JSON: {e}")))?;
    let fields = match root {
        Json::Null => return Err(ThemeError("theme.json is empty.".to_string())),
        Json::Object(f) => f,
        other => {
            return Err(invalid(format!(
                "expected an object, found {}",
                other.type_name()
            )))
        }
    };

    let mut manifest = ThemeManifest::default();
    manifest.schema_version = opt_i32(&fields, "schemaVersion")?.unwrap_or(CURRENT_SCHEMA_VERSION);
    manifest.id = plain_string(&fields, "id")?;
    manifest.name = plain_string(&fields, "name")?;
    manifest.author = opt_string(&fields, "author")?;
    manifest.version = opt_string(&fields, "version")?;
    manifest.description = opt_string(&fields, "description")?;
    manifest.website = opt_string(&fields, "website")?;

    if let Some(d) = section_fields(&fields, "dock")? {
        let mut dock = ThemeDockSection::default();
        dock.background = opt_string(d, "background")?;
        // JSON null elements are silently skipped (like the .NET parser, which
        // treats a null color as "not set"); invalid color strings warn.
        dock.gradient = opt_string_list(d, "gradient")?.map(|v| v.into_iter().flatten().collect());
        dock.gradient_angle = opt_f64(d, "gradientAngle")?;
        dock.opacity = opt_f64(d, "opacity")?;
        dock.corner_radius = opt_i32(d, "cornerRadius")?;
        dock.padding = opt_i32(d, "padding")?;
        dock.border_color = opt_string(d, "borderColor")?;
        dock.border_thickness = opt_f64(d, "borderThickness")?;
        dock.highlight = opt_string(d, "highlight")?;
        if let Some(s) = section_fields(d, "shadow")? {
            let mut shadow = ThemeShadow::default();
            shadow.color = opt_string(s, "color")?;
            shadow.blur = opt_f64(s, "blur")?;
            shadow.spread = opt_f64(s, "spread")?;
            shadow.offset_x = opt_f64(s, "offsetX")?;
            shadow.offset_y = opt_f64(s, "offsetY")?;
            dock.shadow = Some(shadow);
        }
        if let Some(i) = section_fields(d, "image")? {
            let mut image = ThemeImage::default();
            image.path = opt_string(i, "path")?;
            image.slice = opt_f64_list(i, "slice")?;
            image.opacity = opt_f64(i, "opacity")?;
            dock.image = Some(image);
        }
        manifest.dock = Some(dock);
    }

    if let Some(s) = section_fields(&fields, "icons")? {
        let mut icons = ThemeIconsSection::default();
        icons.hover_zoom = opt_f64(s, "hoverZoom")?;
        manifest.icons = Some(icons);
    }

    if let Some(s) = section_fields(&fields, "indicator")? {
        let mut ind = ThemeIndicatorSection::default();
        ind.style = opt_string(s, "style")?;
        ind.color = opt_string(s, "color")?;
        ind.size = opt_f64(s, "size")?;
        ind.image = opt_string(s, "image")?;
        manifest.indicator = Some(ind);
    }

    if let Some(s) = section_fields(&fields, "separator")? {
        let mut sep = ThemeSeparatorSection::default();
        sep.style = opt_string(s, "style")?;
        sep.color = opt_string(s, "color")?;
        sep.thickness = opt_f64(s, "thickness")?;
        sep.image = opt_string(s, "image")?;
        sep.image_vertical = opt_string(s, "imageVertical")?;
        manifest.separator = Some(sep);
    }

    if let Some(s) = section_fields(&fields, "tooltip")? {
        let mut tip = ThemeTooltipSection::default();
        tip.background = opt_string(s, "background")?;
        tip.foreground = opt_string(s, "foreground")?;
        tip.border_color = opt_string(s, "borderColor")?;
        tip.corner_radius = opt_i32(s, "cornerRadius")?;
        manifest.tooltip = Some(tip);
    }

    if let Some(s) = section_fields(&fields, "menu")? {
        let mut menu = ThemeMenuSection::default();
        menu.background = opt_string(s, "background")?;
        menu.foreground = opt_string(s, "foreground")?;
        menu.secondary_foreground = opt_string(s, "secondaryForeground")?;
        menu.hover = opt_string(s, "hover")?;
        menu.accent = opt_string(s, "accent")?;
        menu.border_color = opt_string(s, "borderColor")?;
        menu.danger = opt_string(s, "danger")?;
        menu.corner_radius = opt_i32(s, "cornerRadius")?;
        manifest.menu = Some(menu);
    }

    if !is_valid_id(&manifest.id) {
        return Err(ThemeError(format!(
            "Invalid theme id '{}': use 2-64 lowercase letters, digits, '.', '_' or '-', without a trailing dot.",
            manifest.id
        )));
    }
    if manifest.name.trim().is_empty() {
        return Err(ThemeError("The theme has no name.".to_string()));
    }
    if manifest.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(ThemeError(format!(
            "The theme needs a newer Cedro Modern Dock (format v{}).",
            manifest.schema_version
        )));
    }

    let mut warnings = Vec::new();
    sanitize(&mut manifest, &mut warnings);
    Ok(LoadedTheme {
        manifest,
        directory: directory.map(|p| p.to_path_buf()),
        is_built_in,
        warnings,
    })
}

fn sanitize(m: &mut ThemeManifest, w: &mut Vec<String>) {
    m.name = truncate(m.name.trim(), 60);
    m.author = m.author.take().map(|s| truncate(s.trim(), 60));
    m.version = m.version.take().map(|s| truncate(s.trim(), 20));
    m.description = m.description.take().map(|s| truncate(s.trim(), 300));
    if let Some(site) = &m.website {
        if !is_http_url(site) {
            w.push("website must be an http(s) URL; ignored.".to_string());
            m.website = None;
        }
    }

    if let Some(d) = m.dock.as_mut() {
        d.background = check_color(d.background.take(), "dock.background", w);
        if let Some(gradient) = d.gradient.take() {
            let colors: Vec<String> = gradient
                .into_iter()
                .filter_map(|c| check_color(Some(c), "dock.gradient", w))
                .collect();
            if colors.len() < 2 {
                w.push("dock.gradient needs at least 2 colors; ignored.".to_string());
                d.gradient = None;
            } else {
                d.gradient = Some(colors);
            }
        }
        d.gradient_angle = d.gradient_angle.map(|v| v.clamp(-360.0, 360.0));
        d.opacity = d.opacity.map(|v| v.clamp(0.0, 1.0));
        d.corner_radius = d.corner_radius.map(|v| v.clamp(0, 60));
        d.padding = d.padding.map(|v| v.clamp(0, 40));
        d.border_color = check_color(d.border_color.take(), "dock.borderColor", w);
        d.border_thickness = d.border_thickness.map(|v| v.clamp(0.0, 6.0));
        d.highlight = check_color(d.highlight.take(), "dock.highlight", w);
        if let Some(s) = d.shadow.as_mut() {
            s.color = check_color(s.color.take(), "dock.shadow.color", w);
            s.blur = s.blur.map(|v| v.clamp(0.0, 40.0));
            s.spread = s.spread.map(|v| v.clamp(-20.0, 20.0));
            s.offset_x = s.offset_x.map(|v| v.clamp(-20.0, 20.0));
            s.offset_y = s.offset_y.map(|v| v.clamp(-20.0, 20.0));
            if s.color.is_none() {
                d.shadow = None;
            }
        }
        if let Some(img) = d.image.as_mut() {
            img.path = check_image_path(img.path.take(), "dock.image.path", w);
            img.opacity = img.opacity.map(|v| v.clamp(0.0, 1.0));
            if let Some(slice) = &img.slice {
                if slice.len() != 4 || slice.iter().any(|v| *v < 0.0 || *v > 512.0) {
                    w.push("dock.image.slice must be [left, top, right, bottom] in 0..512; ignored.".to_string());
                    img.slice = None;
                }
            }
            if img.path.is_none() {
                d.image = None;
            }
        }
    }

    if let Some(icons) = m.icons.as_mut() {
        icons.hover_zoom = icons.hover_zoom.map(|v| v.clamp(1.0, 1.8));
    }

    if let Some(ind) = m.indicator.as_mut() {
        ind.style = check_keyword(ind.style.take(), INDICATOR_STYLES, "indicator.style", w);
        ind.color = check_color(ind.color.take(), "indicator.color", w);
        ind.size = ind.size.map(|v| v.clamp(2.0, 16.0));
        ind.image = check_image_path(ind.image.take(), "indicator.image", w);
        if ind.style.as_deref() == Some("image") && ind.image.is_none() {
            w.push("indicator.style is 'image' but no valid indicator.image; using 'dot'.".to_string());
            ind.style = Some("dot".to_string());
        }
    }

    if let Some(sep) = m.separator.as_mut() {
        sep.style = check_keyword(sep.style.take(), SEPARATOR_STYLES, "separator.style", w);
        sep.color = check_color(sep.color.take(), "separator.color", w);
        sep.thickness = sep.thickness.map(|v| v.clamp(1.0, 8.0));
        sep.image = check_image_path(sep.image.take(), "separator.image", w);
        sep.image_vertical = check_image_path(sep.image_vertical.take(), "separator.imageVertical", w);
        if sep.style.as_deref() == Some("image") && sep.image.is_none() {
            w.push("separator.style is 'image' but no valid separator.image; using 'line'.".to_string());
            sep.style = Some("line".to_string());
        }
    }

    if let Some(t) = m.tooltip.as_mut() {
        t.background = check_color(t.background.take(), "tooltip.background", w);
        t.foreground = check_color(t.foreground.take(), "tooltip.foreground", w);
        t.border_color = check_color(t.border_color.take(), "tooltip.borderColor", w);
        t.corner_radius = t.corner_radius.map(|v| v.clamp(0, 20));
    }

    if let Some(menu) = m.menu.as_mut() {
        menu.background = check_color(menu.background.take(), "menu.background", w);
        menu.foreground = check_color(menu.foreground.take(), "menu.foreground", w);
        menu.secondary_foreground = check_color(menu.secondary_foreground.take(), "menu.secondaryForeground", w);
        menu.hover = check_color(menu.hover.take(), "menu.hover", w);
        menu.accent = check_color(menu.accent.take(), "menu.accent", w);
        menu.border_color = check_color(menu.border_color.take(), "menu.borderColor", w);
        menu.danger = check_color(menu.danger.take(), "menu.danger", w);
        menu.corner_radius = menu.corner_radius.map(|v| v.clamp(0, 20));
    }
}

fn is_http_url(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    let rest = value.trim().split_once("://").map(|(_, r)| r).unwrap_or("");
    !rest.is_empty() && !rest.starts_with('/')
}

fn check_color(value: Option<String>, field: &str, w: &mut Vec<String>) -> Option<String> {
    let value = value?;
    match ThemeColor::try_parse(&value) {
        Some(c) => Some(c.to_hex()),
        None => {
            w.push(format!("{field}: '{value}' is not a color; ignored."));
            None
        }
    }
}

fn check_keyword(value: Option<String>, allowed: &[&str], field: &str, w: &mut Vec<String>) -> Option<String> {
    let value = value?;
    let v = value.trim().to_ascii_lowercase();
    if allowed.contains(&v.as_str()) {
        Some(v)
    } else {
        w.push(format!(
            "{field}: '{value}' is unknown (expected {}); ignored.",
            allowed.join(", ")
        ));
        None
    }
}

fn check_image_path(value: Option<String>, field: &str, w: &mut Vec<String>) -> Option<String> {
    let value = value?;
    if value.trim().is_empty() {
        return None;
    }
    if !is_safe_relative_path(&value) {
        w.push(format!(
            "{field}: '{value}' must be a path inside the theme folder; ignored."
        ));
        return None;
    }
    let ext = Path::new(&value)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default();
    if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        w.push(format!(
            "{field}: '{value}' is not a supported image (png, jpg, bmp, webp, gif); ignored."
        ));
        return None;
    }
    Some(value.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_body(body: &str, dir: Option<&Path>) -> LoadedTheme {
        let json = format!("{{ \"id\": \"test-theme\", \"name\": \"Test\"{}{} }}", if body.is_empty() { "" } else { ", " }, body);
        parse(&json, dir, false).unwrap()
    }

    #[test]
    fn parses_minimal_theme() {
        let t = parse_body("", None);
        assert_eq!(t.id(), "test-theme");
        assert_eq!(t.name(), "Test");
        assert!(t.warnings.is_empty());
        assert!(!t.is_built_in);
        assert!(t.manifest.dock.is_none());
    }

    #[test]
    fn tolerates_comments_trailing_commas_and_case_insensitive_names() {
        let t = parse("{ // comment\n \"ID\": \"abc\", \"Name\": \"X\", }", None, true).unwrap();
        assert_eq!(t.id(), "abc");
        assert!(t.is_built_in);
    }

    #[test]
    fn rejects_invalid_ids() {
        for id in ["", "a", "Upper", "-leading", "has space", "../evil", "a/b", "a\\\\b", "trailing.", "trailing\n"] {
            let json = format!("{{ \"id\": {id:?}, \"name\": \"X\" }}");
            let ex = parse(&json, None, false).unwrap_err();
            assert!(ex.0.contains("id"), "{id:?}: {}", ex.0);
        }
        let too_long = "a".repeat(65);
        assert!(parse(&format!("{{ \"id\": \"{too_long}\", \"name\": \"X\" }}"), None, false).is_err());
        let ok = "a".repeat(64);
        assert_eq!(parse(&format!("{{ \"id\": \"{ok}\", \"name\": \"X\" }}"), None, false).unwrap().id(), ok);
        assert!(parse("{ \"name\": \"X\" }", None, false).is_err());
    }

    #[test]
    fn rejects_missing_name() {
        for json in ["{ \"id\": \"abc\" }", "{ \"id\": \"abc\", \"name\": \"\" }", "{ \"id\": \"abc\", \"name\": \"   \" }"] {
            let ex = parse(json, None, false).unwrap_err();
            assert!(ex.0.contains("name"), "{}", ex.0);
        }
    }

    #[test]
    fn rejects_bad_json() {
        for json in [
            "", "not json", "{ \"id\": \"abc\", ", "null", "[]", "{ \"id\": 42, \"name\": \"X\" }",
            "{ \"id\": \"abc\", \"name\": \"X\", \"dock\": { \"opacity\": \"high\" } }",
        ] {
            assert!(parse(json, None, false).is_err(), "{json:?}");
        }
    }

    #[test]
    fn rejects_newer_schema_version() {
        let ex = parse(&format!("{{ \"schemaVersion\": {}, \"id\": \"abc\", \"name\": \"X\" }}", CURRENT_SCHEMA_VERSION + 1), None, false).unwrap_err();
        assert!(ex.0.contains("newer"));
        assert!(parse(&format!("{{ \"schemaVersion\": {}, \"id\": \"abc\", \"name\": \"X\" }}", CURRENT_SCHEMA_VERSION), None, false).is_ok());
    }

    #[test]
    fn clamps_numeric_ranges() {
        let t = parse_body(r##"
            "dock": {
              "background": "#000",
              "gradientAngle": 999, "opacity": 5, "cornerRadius": 500, "padding": -3,
              "borderThickness": 50,
              "shadow": { "color": "#000", "blur": 100, "spread": -100, "offsetX": 99, "offsetY": -99 },
              "image": { "path": "skin.png", "opacity": -1 }
            },
            "icons": { "hoverZoom": 9 },
            "indicator": { "size": 0 },
            "separator": { "thickness": 100 },
            "tooltip": { "cornerRadius": 99 },
            "menu": { "cornerRadius": -5 }
            "##, None);
        let d = t.manifest.dock.as_ref().unwrap();
        assert_eq!(d.gradient_angle, Some(360.0));
        assert_eq!(d.opacity, Some(1.0));
        assert_eq!(d.corner_radius, Some(60));
        assert_eq!(d.padding, Some(0));
        assert_eq!(d.border_thickness, Some(6.0));
        let s = d.shadow.as_ref().unwrap();
        assert_eq!(s.blur, Some(40.0));
        assert_eq!(s.spread, Some(-20.0));
        assert_eq!(s.offset_x, Some(20.0));
        assert_eq!(s.offset_y, Some(-20.0));
        assert_eq!(d.image.as_ref().unwrap().opacity, Some(0.0));
        assert_eq!(t.manifest.icons.as_ref().unwrap().hover_zoom, Some(1.8));
        assert_eq!(t.manifest.indicator.as_ref().unwrap().size, Some(2.0));
        assert_eq!(t.manifest.separator.as_ref().unwrap().thickness, Some(8.0));
        assert_eq!(t.manifest.tooltip.as_ref().unwrap().corner_radius, Some(20));
        assert_eq!(t.manifest.menu.as_ref().unwrap().corner_radius, Some(0));
        assert!(t.warnings.is_empty(), "{:?}", t.warnings);
        assert_eq!(parse_body("\"icons\": { \"hoverZoom\": 0.2 }", None).manifest.icons.unwrap().hover_zoom, Some(1.0));
    }

    #[test]
    fn normalizes_colors_and_drops_invalid_with_warnings() {
        let t = parse_body("\"dock\": { \"background\": \"rgb(255, 0, 0)\", \"borderColor\": \"#8000\" }", None);
        assert_eq!(t.manifest.dock.as_ref().unwrap().background.as_deref(), Some("#FFFF0000"));
        assert_eq!(t.manifest.dock.as_ref().unwrap().border_color.as_deref(), Some("#88000000"));
        assert!(t.warnings.is_empty());

        let t = parse_body(r##"
            "dock": { "background": "blue", "borderColor": "#12345", "highlight": "#FFF" },
            "tooltip": { "foreground": "rgb(1,2)" },
            "menu": { "accent": "zzz", "hover": "#1FFFFFFF" }
            "##, None);
        let d = t.manifest.dock.as_ref().unwrap();
        assert_eq!(d.background, None);
        assert_eq!(d.border_color, None);
        assert_eq!(d.highlight.as_deref(), Some("#FFFFFFFF"));
        assert_eq!(t.manifest.tooltip.as_ref().unwrap().foreground, None);
        assert_eq!(t.manifest.menu.as_ref().unwrap().accent, None);
        assert_eq!(t.manifest.menu.as_ref().unwrap().hover.as_deref(), Some("#1FFFFFFF"));
        assert_eq!(t.warnings.len(), 4);
        assert!(t.warnings.iter().any(|w| w.contains("dock.background")));
        assert!(t.warnings.iter().any(|w| w.contains("dock.borderColor")));
        assert!(t.warnings.iter().any(|w| w.contains("tooltip.foreground")));
        assert!(t.warnings.iter().any(|w| w.contains("menu.accent")));
    }

    #[test]
    fn shadow_without_color_and_unknown_keywords() {
        let t = parse_body("\"dock\": { \"shadow\": { \"color\": \"nope\", \"blur\": 4 } }", None);
        assert!(t.manifest.dock.unwrap().shadow.is_none());
        assert_eq!(t.warnings.len(), 1);

        let t = parse_body("\"indicator\": { \"style\": \"sparkle\" }, \"separator\": { \"style\": \"zigzag\" }", None);
        assert_eq!(t.manifest.indicator.as_ref().unwrap().style, None);
        assert_eq!(t.manifest.separator.as_ref().unwrap().style, None);
        assert_eq!(t.warnings.len(), 2);

        let t = parse_body("\"indicator\": { \"style\": \" PILL \" }, \"separator\": { \"style\": \"Dots\" }", None);
        assert_eq!(t.manifest.indicator.unwrap().style.as_deref(), Some("pill"));
        assert_eq!(t.manifest.separator.unwrap().style.as_deref(), Some("dots"));
        assert!(t.warnings.is_empty());
    }

    #[test]
    fn unsafe_or_non_image_paths_are_dropped() {
        for path in ["../x.png", "a/../../x.png", "..\\\\x.png", "C:\\\\x.png", "C:x.png", "/x.png", "\\\\\\\\server\\\\share\\\\x.png", "x.exe", "x.png.exe", "x", "dir//x.png", "bad\0.png", "bad\n.png", "bad<name.png", "bad>name.png", "bad\"name.png", "bad|name.png", "bad?name.png", "bad*name.png", "folder. /image.png", "folder./image.png"] {
            let jp = serde_json::to_string(path).unwrap();
            let t = parse_body(&format!(
                "\"dock\": {{ \"image\": {{ \"path\": {jp} }} }}, \"indicator\": {{ \"style\": \"image\", \"image\": {jp} }}, \"separator\": {{ \"style\": \"image\", \"image\": {jp}, \"imageVertical\": {jp} }}"
            ), None);
            assert!(t.manifest.dock.as_ref().unwrap().image.is_none(), "{path:?}");
            assert!(t.manifest.indicator.as_ref().unwrap().image.is_none(), "{path:?}");
            assert_eq!(t.manifest.indicator.as_ref().unwrap().style.as_deref(), Some("dot"), "{path:?}");
            assert!(t.manifest.separator.as_ref().unwrap().image.is_none(), "{path:?}");
            assert!(t.manifest.separator.as_ref().unwrap().image_vertical.is_none(), "{path:?}");
            assert_eq!(t.manifest.separator.as_ref().unwrap().style.as_deref(), Some("line"), "{path:?}");
            // 4 dropped paths + 2 image-style fallbacks (dot / line).
            assert_eq!(t.warnings.len(), 6, "{path:?}: {:?}", t.warnings);
            assert!(t.warnings.iter().any(|w| w.starts_with("dock.image.path:")));
        }

        let t = parse_body("\"indicator\": { \"style\": \"image\", \"image\": \"img\\\\dot.PNG\" }, \"dock\": { \"image\": { \"path\": \"skin.webp\", \"slice\": [1, 2, 3, 4] } }", None);
        assert_eq!(t.manifest.indicator.as_ref().unwrap().image.as_deref(), Some("img/dot.PNG"));
        assert_eq!(t.manifest.indicator.as_ref().unwrap().style.as_deref(), Some("image"));
        let img = t.manifest.dock.as_ref().unwrap().image.as_ref().unwrap();
        assert_eq!(img.path.as_deref(), Some("skin.webp"));
        assert_eq!(img.slice, Some(vec![1.0, 2.0, 3.0, 4.0]));
        assert!(t.warnings.is_empty());
    }

    #[test]
    fn invalid_slices_and_gradients() {
        for slice in ["[1, 2, 3]", "[1, 2, 3, 4, 5]", "[1, -2, 3, 4]", "[1, 2, 3, 513]"] {
            let t = parse_body(&format!("\"dock\": {{ \"image\": {{ \"path\": \"skin.png\", \"slice\": {slice} }} }}"), None);
            let img = t.manifest.dock.as_ref().unwrap().image.as_ref().unwrap();
            assert_eq!(img.slice, None);
            assert_eq!(img.path.as_deref(), Some("skin.png"));
            assert_eq!(t.warnings.len(), 1);
        }
        let t = parse_body("\"dock\": { \"gradient\": [\"#000\", \"nope\"] }", None);
        assert!(t.manifest.dock.as_ref().unwrap().gradient.is_none());
        assert_eq!(t.warnings.len(), 2);
        assert!(t.warnings.iter().any(|w| w.contains("at least 2")));
        let single = parse_body("\"dock\": { \"gradient\": [\"#000\"] }", None);
        assert!(single.manifest.dock.as_ref().unwrap().gradient.is_none());
        assert_eq!(single.warnings.len(), 1);
        let t = parse_body("\"dock\": { \"gradient\": [\"#000\", \"bad\", \"rgb(255,255,255)\"] }", None);
        assert_eq!(t.manifest.dock.as_ref().unwrap().gradient, Some(vec!["#FF000000".into(), "#FFFFFFFF".into()]));
        assert_eq!(t.warnings.len(), 1);
    }

    #[test]
    fn website_and_truncation() {
        assert_eq!(parse_body("\"website\": \"https://example.com/\"", None).manifest.website.as_deref(), Some("https://example.com/"));
        for bad in ["javascript:alert(1)", "file:///C:/x", "not a url", "ftp://x.org"] {
            let t = parse_body(&format!("\"website\": \"{bad}\""), None);
            assert_eq!(t.manifest.website, None);
            assert_eq!(t.warnings.len(), 1);
        }
        let t = parse_body(&format!("\"author\": \"{}\", \"version\": \"{}\", \"description\": \"{}\"", "a".repeat(100), "1".repeat(30), "d".repeat(400)), None);
        assert_eq!(t.manifest.author.unwrap().len(), 60);
        assert_eq!(t.manifest.version.unwrap().len(), 20);
        assert_eq!(t.manifest.description.unwrap().len(), 300);
        let long = parse(&format!("{{ \"id\": \"abc\", \"name\": \"  {}  \" }}", "n".repeat(80)), None, false).unwrap();
        assert_eq!(long.name().chars().count(), 60);
    }

    #[test]
    fn resolve_file_rules() {
        let base = std::env::temp_dir().join(format!("CedroRustParserTest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let theme_dir = base.join("theme");
        std::fs::create_dir_all(theme_dir.join("img")).unwrap();
        std::fs::write(theme_dir.join("img").join("a.png"), "x").unwrap();
        std::fs::write(base.join("outside.png"), "x").unwrap();
        let t = parse("{ \"id\": \"abc\", \"name\": \"X\" }", Some(&theme_dir), false).unwrap();
        assert_eq!(t.resolve_file(Some("img/a.png")), Some(std::fs::canonicalize(theme_dir.join("img").join("a.png")).unwrap()));
        assert_eq!(t.resolve_file(Some("img\\a.png")), t.resolve_file(Some("img/a.png")));
        assert_eq!(t.resolve_file(Some("img/missing.png")), None);
        assert_eq!(t.resolve_file(None), None);
        assert_eq!(t.resolve_file(Some(" ")), None);
        assert_eq!(t.resolve_file(Some("../outside.png")), None);
        assert_eq!(t.resolve_file(Some("..\\outside.png")), None);
        assert_eq!(t.resolve_file(Some("sub/../../outside.png")), None);
        assert_eq!(t.resolve_file(Some(base.join("outside.png").to_str().unwrap())), None);
        let builtin = parse("{ \"id\": \"abc\", \"name\": \"X\" }", None, true).unwrap();
        assert_eq!(builtin.resolve_file(Some("x.png")), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn safe_relative_path_table() {
        for (p, ok) in [
            ("a.png", true), ("a/b/c.png", true), ("a\\b.png", true), ("../a.png", false),
            ("a/../b.png", false), ("/a.png", false), ("C:\\a.png", false), ("C:a.png", false),
            ("a//b.png", false), ("a/", false),
        ] {
            assert_eq!(is_safe_relative_path(p), ok, "{p}");
        }
    }
}
