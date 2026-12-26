//! Contents of a theme's `theme.json`. Every visual property is optional: a
//! property left out keeps the user's own setting or the Cedro default.
//! See docs/THEMES.md for the format.
//!
//! Field order matches the serializer output so written themes are stable.

use serde::{Deserialize, Serialize};

pub const CURRENT_SCHEMA_VERSION: i32 = 1;

fn default_schema() -> i32 {
    CURRENT_SCHEMA_VERSION
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeManifest {
    pub schema_version: i32,
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dock: Option<ThemeDockSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<ThemeIconsSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indicator: Option<ThemeIndicatorSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<ThemeSeparatorSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<ThemeTooltipSection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu: Option<ThemeMenuSection>,
}

impl Default for ThemeManifest {
    fn default() -> Self {
        ThemeManifest {
            schema_version: default_schema(),
            id: String::new(),
            name: String::new(),
            author: None,
            version: None,
            description: None,
            website: None,
            dock: None,
            icons: None,
            indicator: None,
            separator: None,
            tooltip: None,
            menu: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeDockSection {
    /// Solid background color. Ignored when `gradient` is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// 2+ colors for a linear gradient background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<Vec<String>>,
    /// Gradient direction in degrees (0 = left to right, 90 = top to bottom).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient_angle: Option<f64>,
    /// Background opacity 0..1. Left out: user's transparency slider applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_thickness: Option<f64>,
    /// Thin inner line along the top edge (glass reflection).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ThemeShadow>,
    /// Skin image stretched with 9-slice scaling (RocketDock / ObjectDock style).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ThemeImage>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeShadow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset_y: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeImage {
    /// Path relative to the theme folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Non-stretched borders in image pixels: [left, top, right, bottom].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeIconsSection {
    /// Hover magnification, 1.0 (none) to 1.8.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover_zoom: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeIndicatorSection {
    /// dot | line | pill | glow | image | none
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeSeparatorSection {
    /// classic | line | dots | image | space
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    /// Image for a horizontal dock (a vertical bar).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Image for a vertical dock (a horizontal bar). Defaults to `image`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_vertical: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeTooltipSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeMenuSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_foreground: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub danger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<i32>,
}

impl ThemeManifest {
    /// Serializes the manifest as pretty JSON with null values omitted and
    /// non-ASCII text kept readable (equivalent to `ThemeParser.WriteOptions`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}
