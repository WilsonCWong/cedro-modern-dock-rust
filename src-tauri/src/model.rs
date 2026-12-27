//! Dock configuration model. The JSON shape matches the original Java/Jackson
//! and .NET/System.Text.Json `config.json` format (camelCase keys, polymorphic
//! `@type` item discriminator), so existing user configurations load as-is.

use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use std::fmt;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// Positioning mode, serialized as its numeric value (0 = STATIC, 1 = DYNAMIC)
/// to stay compatible with the .NET build. Names ("STATIC"/"DYNAMIC") written
/// by the original Java build are accepted on read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PositioningMode {
    Static,
    Dynamic,
}

impl PositioningMode {
    pub fn as_i32(self) -> i32 {
        match self {
            PositioningMode::Static => 0,
            PositioningMode::Dynamic => 1,
        }
    }
    pub fn from_i64(v: i64) -> Self {
        if v == 1 {
            PositioningMode::Dynamic
        } else {
            PositioningMode::Static
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PositioningMode::Static => "STATIC",
            PositioningMode::Dynamic => "DYNAMIC",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerticalAnchor {
    Top,
    Middle,
    Down,
}

impl VerticalAnchor {
    pub fn as_i32(self) -> i32 {
        match self {
            VerticalAnchor::Top => 0,
            VerticalAnchor::Middle => 1,
            VerticalAnchor::Down => 2,
        }
    }
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => VerticalAnchor::Middle,
            2 => VerticalAnchor::Down,
            _ => VerticalAnchor::Top,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            VerticalAnchor::Top => "TOP",
            VerticalAnchor::Middle => "MIDDLE",
            VerticalAnchor::Down => "DOWN",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HorizontalAnchor {
    Left,
    Middle,
    Right,
}

impl HorizontalAnchor {
    pub fn as_i32(self) -> i32 {
        match self {
            HorizontalAnchor::Left => 0,
            HorizontalAnchor::Middle => 1,
            HorizontalAnchor::Right => 2,
        }
    }
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => HorizontalAnchor::Middle,
            2 => HorizontalAnchor::Right,
            _ => HorizontalAnchor::Left,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            HorizontalAnchor::Left => "LEFT",
            HorizontalAnchor::Middle => "MIDDLE",
            HorizontalAnchor::Right => "RIGHT",
        }
    }
}

/// Supported UI languages. Order matches the original enum (serialized as a
/// number, e.g. PT_BR = 8). Names are accepted on read for Java-written configs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SupportedLanguage {
    EnUs = 0,
    ZhCn = 1,
    ZhTw = 2,
    HiIn = 3,
    EsEs = 4,
    FrFr = 5,
    ArSa = 6,
    BnBd = 7,
    PtBr = 8,
    RuRu = 9,
    UrPk = 10,
    IdId = 11,
    DeDe = 12,
    JaJp = 13,
    PcmNg = 14,
    MrIn = 15,
    TeIn = 16,
    TrTr = 17,
    TaIn = 18,
    YueHk = 19,
    ViVn = 20,
}

impl SupportedLanguage {
    pub const ALL: [SupportedLanguage; 21] = [
        SupportedLanguage::EnUs,
        SupportedLanguage::ZhCn,
        SupportedLanguage::ZhTw,
        SupportedLanguage::HiIn,
        SupportedLanguage::EsEs,
        SupportedLanguage::FrFr,
        SupportedLanguage::ArSa,
        SupportedLanguage::BnBd,
        SupportedLanguage::PtBr,
        SupportedLanguage::RuRu,
        SupportedLanguage::UrPk,
        SupportedLanguage::IdId,
        SupportedLanguage::DeDe,
        SupportedLanguage::JaJp,
        SupportedLanguage::PcmNg,
        SupportedLanguage::MrIn,
        SupportedLanguage::TeIn,
        SupportedLanguage::TrTr,
        SupportedLanguage::TaIn,
        SupportedLanguage::YueHk,
        SupportedLanguage::ViVn,
    ];

    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => SupportedLanguage::ZhCn,
            2 => SupportedLanguage::ZhTw,
            3 => SupportedLanguage::HiIn,
            4 => SupportedLanguage::EsEs,
            5 => SupportedLanguage::FrFr,
            6 => SupportedLanguage::ArSa,
            7 => SupportedLanguage::BnBd,
            8 => SupportedLanguage::PtBr,
            9 => SupportedLanguage::RuRu,
            10 => SupportedLanguage::UrPk,
            11 => SupportedLanguage::IdId,
            12 => SupportedLanguage::DeDe,
            13 => SupportedLanguage::JaJp,
            14 => SupportedLanguage::PcmNg,
            15 => SupportedLanguage::MrIn,
            16 => SupportedLanguage::TeIn,
            17 => SupportedLanguage::TrTr,
            18 => SupportedLanguage::TaIn,
            19 => SupportedLanguage::YueHk,
            20 => SupportedLanguage::ViVn,
            _ => SupportedLanguage::EnUs,
        }
    }

    /// Config file / enum name, e.g. "EN_US", "PT_BR".
    pub fn name(self) -> &'static str {
        match self {
            SupportedLanguage::EnUs => "EN_US",
            SupportedLanguage::ZhCn => "ZH_CN",
            SupportedLanguage::ZhTw => "ZH_TW",
            SupportedLanguage::HiIn => "HI_IN",
            SupportedLanguage::EsEs => "ES_ES",
            SupportedLanguage::FrFr => "FR_FR",
            SupportedLanguage::ArSa => "AR_SA",
            SupportedLanguage::BnBd => "BN_BD",
            SupportedLanguage::PtBr => "PT_BR",
            SupportedLanguage::RuRu => "RU_RU",
            SupportedLanguage::UrPk => "UR_PK",
            SupportedLanguage::IdId => "ID_ID",
            SupportedLanguage::DeDe => "DE_DE",
            SupportedLanguage::JaJp => "JA_JP",
            SupportedLanguage::PcmNg => "PCM_NG",
            SupportedLanguage::MrIn => "MR_IN",
            SupportedLanguage::TeIn => "TE_IN",
            SupportedLanguage::TrTr => "TR_TR",
            SupportedLanguage::TaIn => "TA_IN",
            SupportedLanguage::YueHk => "YUE_HK",
            SupportedLanguage::ViVn => "VI_VN",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let up = s.trim().to_ascii_uppercase();
        Self::ALL.into_iter().find(|l| l.name() == up)
    }

    /// Resource bundle suffix (e.g. "pt_BR"), matching `messages_pt_BR.properties`.
    pub fn bundle_suffix(self) -> &'static str {
        self.name()
    }

    /// Native display name shown in the language selector.
    pub fn native_name(self) -> &'static str {
        match self {
            SupportedLanguage::EnUs => "English",
            SupportedLanguage::ZhCn => "简体中文",
            SupportedLanguage::ZhTw => "繁體中文",
            SupportedLanguage::HiIn => "हिन्दी",
            SupportedLanguage::EsEs => "Español",
            SupportedLanguage::FrFr => "Français",
            SupportedLanguage::ArSa => "العربية",
            SupportedLanguage::BnBd => "বাংলা",
            SupportedLanguage::PtBr => "Português (Brasil)",
            SupportedLanguage::RuRu => "Русский",
            SupportedLanguage::UrPk => "اردو",
            SupportedLanguage::IdId => "Bahasa Indonesia",
            SupportedLanguage::DeDe => "Deutsch",
            SupportedLanguage::JaJp => "日本語",
            SupportedLanguage::PcmNg => "Naijá",
            SupportedLanguage::MrIn => "मराठी",
            SupportedLanguage::TeIn => "తెలుగు",
            SupportedLanguage::TrTr => "Türkçe",
            SupportedLanguage::TaIn => "தமிழ்",
            SupportedLanguage::YueHk => "粵語",
            SupportedLanguage::ViVn => "Tiếng Việt",
        }
    }
}

// Custom serde: enums are written as numbers, read from numbers or names.

macro_rules! enum_serde {
    ($ty:ident) => {
        impl Serialize for $ty {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_i32(self.as_i32())
            }
        }
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> Visitor<'de> for V {
                    type Value = $ty;
                    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                        write!(f, "an integer or enum name")
                    }
                    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                        Ok($ty::from_i64(v))
                    }
                    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                        Ok($ty::from_i64(v as i64))
                    }
                    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                        $ty::from_name(v)
                            .ok_or_else(|| E::custom(format!("unknown enum value '{}'", v)))
                    }
                }
                deserializer.deserialize_any(V)
            }
        }
    };
}

impl PositioningMode {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "STATIC" => Some(PositioningMode::Static),
            "DYNAMIC" => Some(PositioningMode::Dynamic),
            _ => None,
        }
    }
}
impl VerticalAnchor {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "TOP" => Some(VerticalAnchor::Top),
            "MIDDLE" => Some(VerticalAnchor::Middle),
            "DOWN" => Some(VerticalAnchor::Down),
            _ => None,
        }
    }
}
impl HorizontalAnchor {
    fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "LEFT" => Some(HorizontalAnchor::Left),
            "MIDDLE" => Some(HorizontalAnchor::Middle),
            "RIGHT" => Some(HorizontalAnchor::Right),
            _ => None,
        }
    }
}

enum_serde!(PositioningMode);
enum_serde!(VerticalAnchor);
enum_serde!(HorizontalAnchor);
enum_serde!(SupportedLanguage);

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<String>,
    /// Shortcut launch target when it differs from the tracked executable (Squirrel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_path: Option<String>,
}

impl ProgramItem {
    pub fn new(label: impl Into<String>, exe_path: impl Into<String>) -> Self {
        ProgramItem {
            label: label.into(),
            path: exe_path.into(),
            arguments: String::new(),
            working_directory: None,
            launch_path: None,
        }
    }
    pub fn executable_path(&self) -> &str {
        &self.path
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub path: String,
}

impl FolderItem {
    pub fn new(label: impl Into<String>, folder_path: impl Into<String>) -> Self {
        FolderItem {
            label: label.into(),
            path: folder_path.into(),
        }
    }
    pub fn folder_path(&self) -> &str {
        &self.path
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsModuleItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub module: String,
}

impl WindowsModuleItem {
    pub fn new(label: impl Into<String>, module: impl Into<String>) -> Self {
        let module = module.into();
        let path = match module.as_str() {
            "start" => "/com/github/arthurdeka/cedromoderndock/icons/start_menu.png",
            "mypc" => "/com/github/arthurdeka/cedromoderndock/icons/my_computer.png",
            "trash" => "/com/github/arthurdeka/cedromoderndock/icons/trash.png",
            "ctrlpnl" => "/com/github/arthurdeka/cedromoderndock/icons/control.png",
            "pconfig" => "/com/github/arthurdeka/cedromoderndock/icons/windows_settings.png",
            _ => "",
        };
        WindowsModuleItem {
            label: label.into(),
            path: path.to_string(),
            module,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsItem {
    #[serde(default = "default_settings_label")]
    pub label: String,
    #[serde(default = "default_settings_path")]
    pub path: String,
}

fn default_settings_label() -> String {
    "Settings".to_string()
}
fn default_settings_path() -> String {
    "/com/github/arthurdeka/cedromoderndock/icons/settings.png".to_string()
}

impl Default for SettingsItem {
    fn default() -> Self {
        SettingsItem {
            label: default_settings_label(),
            path: default_settings_path(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeparatorItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub path: String,
}

/// A dock item. Serialized with the `@type` discriminator used by the Java and
/// .NET builds (`programItem`, `folderItem`, `windowsModuleItem`,
/// `settingsItem`, `separatorItem`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "@type")]
pub enum DockItem {
    #[serde(rename = "programItem")]
    Program(ProgramItem),
    #[serde(rename = "folderItem")]
    Folder(FolderItem),
    #[serde(rename = "windowsModuleItem")]
    WindowsModule(WindowsModuleItem),
    #[serde(rename = "settingsItem")]
    Settings(SettingsItem),
    #[serde(rename = "separatorItem")]
    Separator(SeparatorItem),
}

impl DockItem {
    pub fn label(&self) -> &str {
        match self {
            DockItem::Program(i) => &i.label,
            DockItem::Folder(i) => &i.label,
            DockItem::WindowsModule(i) => &i.label,
            DockItem::Settings(i) => &i.label,
            DockItem::Separator(i) => &i.label,
        }
    }
    pub fn set_label(&mut self, new_label: &str) {
        match self {
            DockItem::Program(i) => i.label = new_label.to_string(),
            DockItem::Folder(i) => i.label = new_label.to_string(),
            DockItem::WindowsModule(i) => i.label = new_label.to_string(),
            DockItem::Settings(i) => i.label = new_label.to_string(),
            DockItem::Separator(i) => i.label = new_label.to_string(),
        }
    }
    pub fn path(&self) -> &str {
        match self {
            DockItem::Program(i) => &i.path,
            DockItem::Folder(i) => &i.path,
            DockItem::WindowsModule(i) => &i.path,
            DockItem::Settings(i) => &i.path,
            DockItem::Separator(i) => &i.path,
        }
    }
    pub fn set_path(&mut self, new_path: &str) {
        match self {
            DockItem::Program(i) => i.path = new_path.to_string(),
            DockItem::Folder(i) => i.path = new_path.to_string(),
            DockItem::WindowsModule(i) => i.path = new_path.to_string(),
            DockItem::Settings(i) => i.path = new_path.to_string(),
            DockItem::Separator(i) => i.path = new_path.to_string(),
        }
    }
    pub fn is_program(&self) -> bool {
        matches!(self, DockItem::Program(_))
    }
    pub fn is_folder(&self) -> bool {
        matches!(self, DockItem::Folder(_))
    }
    pub fn is_settings(&self) -> bool {
        matches!(self, DockItem::Settings(_))
    }
    pub fn is_separator(&self) -> bool {
        matches!(self, DockItem::Separator(_))
    }
    /// Program and folder items can be renamed and retargeted.
    pub fn can_edit(&self) -> bool {
        matches!(self, DockItem::Program(_) | DockItem::Folder(_))
    }
    /// The settings item must stay in the dock.
    pub fn can_remove(&self) -> bool {
        !matches!(self, DockItem::Settings(_))
    }
    pub fn executable_path(&self) -> Option<&str> {
        match self {
            DockItem::Program(p) => Some(&p.path),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// DockModel
// ---------------------------------------------------------------------------

fn default_icons_size() -> i32 {
    24
}
fn default_spacing() -> i32 {
    0
}
fn default_transparency() -> f64 {
    0.3
}
fn default_rounding() -> i32 {
    10
}
fn default_padding() -> i32 {
    10
}
fn default_dock_color() -> String {
    "0, 0, 0, ".to_string()
}
fn default_anchor_v() -> VerticalAnchor {
    VerticalAnchor::Top
}
fn default_anchor_h() -> HorizontalAnchor {
    HorizontalAnchor::Middle
}
fn default_spacing_px() -> i32 {
    20
}
fn default_language() -> SupportedLanguage {
    SupportedLanguage::EnUs
}
fn default_true() -> bool {
    true
}
fn default_tint_color() -> String {
    "0, 80, 140".to_string()
}
fn default_theme_id() -> String {
    "cedro".to_string()
}
fn default_discreet_delay() -> i32 {
    300
}
fn default_discreet_opacity() -> i32 {
    15
}
fn default_positioning_mode() -> PositioningMode {
    PositioningMode::Static
}

/// A single dock's configuration: its items, appearance, positioning and
/// dock-specific behavior. Shared settings (language, theme) live in `AppModel`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockModel {
    pub items: Vec<DockItem>,
    #[serde(rename = "iconsSize")]
    pub icons_size: i32,
    #[serde(rename = "spacingBetweenIcons")]
    pub spacing_between_icons: i32,
    #[serde(rename = "dockTransparency")]
    pub dock_transparency: f64,
    #[serde(rename = "dockBorderRounding")]
    pub dock_border_rounding: i32,
    #[serde(rename = "dockPadding")]
    pub dock_padding: i32,
    #[serde(rename = "dockColorRGB")]
    pub dock_color_rgb: String,
    #[serde(rename = "dockPositionX")]
    pub dock_position_x: f64,
    #[serde(rename = "dockPositionY")]
    pub dock_position_y: f64,
    #[serde(rename = "positioningMode")]
    pub positioning_mode: PositioningMode,
    #[serde(rename = "verticalAnchor")]
    pub vertical_anchor: VerticalAnchor,
    #[serde(rename = "horizontalAnchor")]
    pub horizontal_anchor: HorizontalAnchor,
    #[serde(rename = "topSpacing")]
    pub top_spacing: i32,
    #[serde(rename = "leftSpacing")]
    pub left_spacing: i32,
    #[serde(rename = "rightSpacing")]
    pub right_spacing: i32,
    #[serde(rename = "bottomSpacing")]
    pub bottom_spacing: i32,
    /// Device name of the monitor used for static positioning (e.g.
    /// `\\.\DISPLAY1`). Missing or empty means the primary monitor.
    #[serde(rename = "staticMonitor", default, skip_serializing_if = "Option::is_none")]
    pub static_monitor: Option<String>,
    #[serde(rename = "showUnpinnedRunningApps")]
    pub show_unpinned_running_apps: bool,
    #[serde(rename = "verticalDock")]
    pub vertical_dock: bool,
    #[serde(rename = "tintIcons")]
    pub tint_icons: bool,
    #[serde(rename = "tintColorRGB")]
    pub tint_color_rgb: String,
    /// When false, pinned icons can be reordered by drag and drop on the dock.
    #[serde(rename = "iconsLocked")]
    pub icons_locked: bool,
    /// When true, the built-in Settings dock item is kept in the config but
    /// omitted from the dock (Settings remains reachable from the tray icon).
    #[serde(rename = "hideSettingsItem")]
    pub hide_settings_item: bool,
    /// Discreet mode ("autoHide" key for config compatibility).
    #[serde(rename = "autoHide")]
    pub discreet_mode: bool,
    #[serde(rename = "autoHideDelay")]
    pub discreet_mode_delay: i32,
    #[serde(rename = "discreetModeOpacity")]
    pub discreet_mode_opacity: i32,
    /// Stable identifier matching this dock's window and settings selection.
    pub id: u32,
}

impl Default for DockModel {
    fn default() -> Self {
        DockModel {
            items: Vec::new(),
            icons_size: default_icons_size(),
            spacing_between_icons: default_spacing(),
            dock_transparency: default_transparency(),
            dock_border_rounding: default_rounding(),
            dock_padding: default_padding(),
            dock_color_rgb: default_dock_color(),
            dock_position_x: 0.0,
            dock_position_y: 0.0,
            positioning_mode: default_positioning_mode(),
            vertical_anchor: default_anchor_v(),
            horizontal_anchor: default_anchor_h(),
            top_spacing: default_spacing_px(),
            left_spacing: default_spacing_px(),
            right_spacing: default_spacing_px(),
            bottom_spacing: default_spacing_px(),
            static_monitor: None,
            show_unpinned_running_apps: default_true(),
            vertical_dock: false,
            tint_icons: false,
            tint_color_rgb: default_tint_color(),
            icons_locked: true,
            hide_settings_item: false,
            discreet_mode: false,
            discreet_mode_delay: default_discreet_delay(),
            discreet_mode_opacity: default_discreet_opacity(),
            id: 1,
        }
    }
}

impl DockModel {
    pub fn add_item(&mut self, item: DockItem) {
        self.items.push(item);
    }

    pub fn insert_item(&mut self, index: usize, item: DockItem) {
        let idx = index.min(self.items.len());
        self.items.insert(idx, item);
    }

    pub fn remove_item(&mut self, index: usize) -> bool {
        if index < self.items.len() {
            self.items.remove(index);
            true
        } else {
            false
        }
    }

    pub fn load_default_items(&mut self) {
        self.items.push(DockItem::Settings(SettingsItem::default()));
    }

    pub fn swap_items(&mut self, a: usize, b: usize) {
        if a < self.items.len() && b < self.items.len() {
            self.items.swap(a, b);
        }
    }

    /// Moves the item at `from_index` into the gap at `to_index` (0..=len):
    /// the item ends up at that final position, with the others shifting.
    pub fn move_item(&mut self, from_index: usize, to_index: usize) {
        let len = self.items.len();
        if from_index >= len {
            return;
        }
        let mut to = to_index.min(len);
        if from_index == to {
            return;
        }
        let item = self.items.remove(from_index);
        // After removal the gap index shifts left when moving downwards.
        if to > from_index {
            to -= 1;
        }
        self.items.insert(to, item);
    }

    pub fn set_dock_position(&mut self, x: f64, y: f64) {
        self.dock_position_x = x;
        self.dock_position_y = y;
    }
}

// ---------------------------------------------------------------------------
// AppModel (root configuration)
// ---------------------------------------------------------------------------

/// Root persisted configuration: shared settings (`language`, `themeId`) and
/// every configured dock (`docks`). Backward compatible with the original
/// single-dock flat config format (a file without `docks` loads as one dock)
/// and writes the first dock's fields at the top level as well, so the
/// original single-dock app can still read the file.
#[derive(Clone, Debug, PartialEq)]
pub struct AppModel {
    pub language: SupportedLanguage,
    pub theme_id: String,
    pub docks: Vec<DockModel>,
}

impl Default for AppModel {
    fn default() -> Self {
        let mut dock = DockModel::default();
        dock.load_default_items();
        AppModel {
            language: default_language(),
            theme_id: default_theme_id(),
            docks: vec![dock],
        }
    }
}

impl AppModel {
    /// Ensures there is at least one dock, every dock has a unique nonzero id,
    /// and shared defaults are present.
    pub fn normalize(&mut self) {
        if self.theme_id.trim().is_empty() {
            self.theme_id = default_theme_id();
        }
        if self.docks.is_empty() {
            let mut dock = DockModel::default();
            dock.load_default_items();
            self.docks.push(dock);
        }
        let mut used: Vec<u32> = self.docks.iter().map(|d| d.id).filter(|id| *id != 0).collect();
        used.sort_unstable();
        used.dedup();
        let mut next = used.last().copied().unwrap_or(0) + 1;
        let mut seen: Vec<u32> = Vec::new();
        for dock in &mut self.docks {
            if dock.id == 0 || seen.contains(&dock.id) {
                dock.id = next;
                next += 1;
            }
            seen.push(dock.id);
        }
    }

    pub fn next_dock_id(&self) -> u32 {
        self.docks.iter().map(|d| d.id).max().unwrap_or(0).saturating_add(1).max(1)
    }

    pub fn dock(&self, id: u32) -> Option<&DockModel> {
        self.docks.iter().find(|d| d.id == id)
    }

    pub fn dock_or_first(&self, id: Option<u32>) -> Option<&DockModel> {
        id.and_then(|id| self.dock(id)).or_else(|| self.docks.first())
    }

    pub fn dock_mut(&mut self, id: u32) -> Option<&mut DockModel> {
        self.docks.iter_mut().find(|d| d.id == id)
    }
}

impl Serialize for AppModel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Out<'a> {
            #[serde(flatten)]
            first: &'a DockModel,
            language: SupportedLanguage,
            #[serde(rename = "themeId")]
            theme_id: &'a str,
            docks: &'a [DockModel],
        }
        let fallback = DockModel::default();
        let first = self.docks.first().unwrap_or(&fallback);
        Out {
            first,
            language: self.language,
            theme_id: &self.theme_id,
            docks: &self.docks,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for AppModel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let map = value
            .as_object()
            .ok_or_else(|| de::Error::custom("expected a JSON object"))?;
        if matches!(map.get("docks"), Some(serde_json::Value::Array(_))) {
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct MultiFile {
                language: Option<SupportedLanguage>,
                #[serde(rename = "themeId")]
                theme_id: Option<String>,
                docks: Vec<DockModel>,
            }
            let multi: MultiFile = serde_json::from_value(value).map_err(de::Error::custom)?;
            let mut app = AppModel {
                language: multi.language.unwrap_or_else(default_language),
                theme_id: multi.theme_id.unwrap_or_else(default_theme_id),
                docks: multi.docks,
            };
            app.normalize();
            Ok(app)
        } else {
            // Legacy flat single-dock config.
            let dock: DockModel = serde_json::from_value(value.clone()).map_err(de::Error::custom)?;
            #[derive(Deserialize, Default)]
            #[serde(default)]
            struct LegacyGlobals {
                language: Option<SupportedLanguage>,
                #[serde(rename = "themeId")]
                theme_id: Option<String>,
            }
            let globals: LegacyGlobals = serde_json::from_value(value).map_err(de::Error::custom)?;
            let mut app = AppModel {
                language: globals.language.unwrap_or_else(default_language),
                theme_id: globals.theme_id.unwrap_or_else(default_theme_id),
                docks: vec![dock],
            };
            app.normalize();
            Ok(app)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl DockModel {
        fn icon_size(&self) -> i32 {
            self.icons_size
        }
    }

    #[test]
    fn serializes_tag_first_and_skips_null_launch_details() {
        let mut model = DockModel::default();
        model.add_item(DockItem::Program(ProgramItem::new("Editor", r"C:\tools\Editor.exe")));
        model.add_item(DockItem::Settings(SettingsItem::default()));
        let json = serde_json::to_string(&model).unwrap();
        assert!(json.starts_with(r#"{"items":[{"@type":"programItem","label":"Editor","path":"C:\\tools\\Editor.exe","arguments":""},{"@type":"settingsItem","label":"Settings","path":"/com/github/arthurdeka/cedromoderndock/icons/settings.png"}]"#), "{}", json);
        assert!(!json.contains("null"));
        assert!(json.contains(r#""iconsSize":24"#));
        assert!(json.contains(r#""dockColorRGB":"0, 0, 0, ""#));
        assert!(json.contains(r#""positioningMode":0"#));
        assert!(json.contains(r#""horizontalAnchor":1"#));
        assert!(json.contains(r#""autoHide":false"#));
        assert!(json.contains(r#""hideSettingsItem":false"#));
        assert!(!json.contains("staticMonitor"));
        assert!(!json.contains("language"));
        assert!(!json.contains("themeId"));
    }

    #[test]
    fn static_monitor_and_hidden_settings_item_round_trip() {
        let model: DockModel = serde_json::from_str(
            r#"{"staticMonitor":"\\\\.\\DISPLAY2","hideSettingsItem":true}"#,
        )
        .unwrap();
        assert_eq!(model.static_monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        assert!(model.hide_settings_item);
        let json = serde_json::to_string(&model).unwrap();
        assert!(json.contains(r#""staticMonitor":"\\\\.\\DISPLAY2""#));
        assert!(json.contains(r#""hideSettingsItem":true"#));
    }

    #[test]
    fn deserializes_minimal_program_and_defaults() {
        let model: DockModel = serde_json::from_str(
            r#"{"items":[{"@type":"programItem","label":"Editor","path":"C:\\tools\\Editor.exe"}]}"#,
        )
        .unwrap();
        assert_eq!(model.items.len(), 1);
        match &model.items[0] {
            DockItem::Program(p) => {
                assert_eq!(p.arguments, "");
                assert_eq!(p.working_directory, None);
                assert_eq!(p.launch_path, None);
                assert_eq!(p.executable_path(), r"C:\tools\Editor.exe");
            }
            _ => panic!("wrong type"),
        }
        assert_eq!(model.icon_size(), 24);
        assert_eq!(model.dock_padding, 10);
        assert!(model.icons_locked);
        assert_eq!(model.id, 1);
    }

    #[test]
    fn accepts_enum_names_from_java_configs() {
        let app: AppModel = serde_json::from_str(
            r#"{"positioningMode":"DYNAMIC","verticalAnchor":"DOWN","horizontalAnchor":"RIGHT","language":"PT_BR","themeId":"givre"}"#,
        )
        .unwrap();
        let model = app.dock(1).unwrap();
        assert_eq!(model.positioning_mode, PositioningMode::Dynamic);
        assert_eq!(model.vertical_anchor, VerticalAnchor::Down);
        assert_eq!(model.horizontal_anchor, HorizontalAnchor::Right);
        assert_eq!(app.language, SupportedLanguage::PtBr);
        assert_eq!(app.theme_id, "givre");
    }

    #[test]
    fn move_item_gap_semantics() {
        let mut m = DockModel::default();
        m.add_item(DockItem::Settings(SettingsItem::default()));
        m.add_item(DockItem::Program(ProgramItem::new("A", "a")));
        m.add_item(DockItem::Program(ProgramItem::new("B", "b")));
        m.add_item(DockItem::Program(ProgramItem::new("C", "c")));
        m.move_item(0, 3);
        let labels: Vec<&str> = m.items.iter().map(|i| i.label()).collect();
        assert_eq!(labels, vec!["A", "B", "Settings", "C"]);
        m.move_item(3, 0);
        let labels: Vec<&str> = m.items.iter().map(|i| i.label()).collect();
        assert_eq!(labels, vec!["C", "A", "B", "Settings"]);
        m.move_item(0, 99);
        let labels: Vec<&str> = m.items.iter().map(|i| i.label()).collect();
        assert_eq!(labels, vec!["A", "B", "Settings", "C"]);
    }

    #[test]
    fn rejects_wrong_types() {
        let r: Result<DockModel, _> = serde_json::from_str(r#"{"iconsSize":"24"}"#);
        assert!(r.is_err());
        let r: Result<DockModel, _> = serde_json::from_str(r#"{"items":[{"label":"x"}]}"#);
        assert!(r.is_err());
        let r: Result<DockModel, _> = serde_json::from_str(r#"{"items":[{"@type":"nope"}]}"#);
        assert!(r.is_err());
    }

    #[test]
    fn unknown_properties_are_ignored() {
        let model: DockModel =
            serde_json::from_str(r#"{"foo":123,"items":[{"@type":"separatorItem","bar":true}]}"#)
                .unwrap();
        assert_eq!(model.items, vec![DockItem::Separator(SeparatorItem::default())]);
    }

    #[test]
    fn legacy_flat_config_loads_as_single_dock() {
        let app: AppModel = serde_json::from_str(
            r#"{"items":[{"@type":"programItem","label":"A","path":"a.exe"}],"iconsSize":32,"positioningMode":"DYNAMIC","language":"PT_BR","themeId":"givre"}"#,
        )
        .unwrap();
        assert_eq!(app.language, SupportedLanguage::PtBr);
        assert_eq!(app.theme_id, "givre");
        assert_eq!(app.docks.len(), 1);
        let d = &app.docks[0];
        assert_eq!(d.id, 1);
        assert_eq!(d.icons_size, 32);
        assert_eq!(d.positioning_mode, PositioningMode::Dynamic);
        assert_eq!(d.items.len(), 1);
    }

    #[test]
    fn app_model_round_trips_multiple_docks_and_shared_settings() {
        let mut app = AppModel::default();
        let mut second = DockModel::default();
        second.id = 2;
        second.icons_size = 40;
        second.dock_padding = 4;
        second.vertical_dock = true;
        second.positioning_mode = PositioningMode::Dynamic;
        second.set_dock_position(100.0, 200.0);
        second.add_item(DockItem::Folder(FolderItem::new("Docs", r"C:\Docs")));
        app.docks[0].icons_size = 20;
        app.docks.push(second);
        app.language = SupportedLanguage::DeDe;
        app.theme_id = "givre".into();

        let json = serde_json::to_string(&app).unwrap();
        assert!(json.contains(r#""language":12"#));
        assert!(json.contains(r#""themeId":"givre""#));
        assert!(json.contains(r#""docks""#));
        // Legacy top-level mirror of the first dock is preserved for the original app.
        assert!(json.contains(r#""iconsSize":20"#));

        let loaded: AppModel = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, app);
    }

    #[test]
    fn app_model_normalizes_ids_and_ensures_a_dock() {
        let app: AppModel = serde_json::from_str(r#"{"docks":[{"items":[]},{"items":[]}]}"#).unwrap();
        assert_eq!(app.docks.len(), 2);
        assert!(app.docks[0].id != 0 && app.docks[1].id != 0);
        assert_ne!(app.docks[0].id, app.docks[1].id);

        let mut empty = AppModel { language: default_language(), theme_id: String::new(), docks: Vec::new() };
        empty.normalize();
        assert_eq!(empty.docks.len(), 1);
        assert!(empty.docks[0].items.iter().any(|i| i.is_settings()));
        assert_eq!(empty.theme_id, "cedro");
    }
}
