//! Localization through the original 21 Java-style `.properties` bundles.
//! The English bundle is loaded first so keys missing from the selected
//! language fall back to English silently.

use crate::model::{DockItem, SupportedLanguage};
use std::collections::BTreeMap;

macro_rules! bundles {
    ($( $lang:path => $file:literal ),* $(,)?) => {
        pub fn bundle_text(lang: SupportedLanguage) -> &'static str {
            match lang {
                $( $lang => include_str!(concat!("../assets/i18n/", $file)), )*
            }
        }
    };
}

bundles! {
    SupportedLanguage::EnUs => "messages_en_US.properties",
    SupportedLanguage::ZhCn => "messages_zh_CN.properties",
    SupportedLanguage::ZhTw => "messages_zh_TW.properties",
    SupportedLanguage::HiIn => "messages_hi_IN.properties",
    SupportedLanguage::EsEs => "messages_es_ES.properties",
    SupportedLanguage::FrFr => "messages_fr_FR.properties",
    SupportedLanguage::ArSa => "messages_ar_SA.properties",
    SupportedLanguage::BnBd => "messages_bn_BD.properties",
    SupportedLanguage::PtBr => "messages_pt_BR.properties",
    SupportedLanguage::RuRu => "messages_ru_RU.properties",
    SupportedLanguage::UrPk => "messages_ur_PK.properties",
    SupportedLanguage::IdId => "messages_id_ID.properties",
    SupportedLanguage::DeDe => "messages_de_DE.properties",
    SupportedLanguage::JaJp => "messages_ja_JP.properties",
    SupportedLanguage::PcmNg => "messages_pcm_NG.properties",
    SupportedLanguage::MrIn => "messages_mr_IN.properties",
    SupportedLanguage::TeIn => "messages_te_IN.properties",
    SupportedLanguage::TrTr => "messages_tr_TR.properties",
    SupportedLanguage::TaIn => "messages_ta_IN.properties",
    SupportedLanguage::YueHk => "messages_yue_HK.properties",
    SupportedLanguage::ViVn => "messages_vi_VN.properties",
}

/// Resolves `\uXXXX` escape sequences to their actual characters.
fn unescape_unicode(value: &str) -> String {
    if !value.contains("\\u") {
        return value.to_string();
    }
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\'
            && i + 5 < chars.len()
            && chars[i + 1] == 'u'
            && let Ok(code) = u32::from_str_radix(&chars[i + 2..i + 6].iter().collect::<String>(), 16)
            && let Some(ch) = char::from_u32(code)
        {
            out.push(ch);
            i += 6;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn load_into(text: &str, target: &mut BTreeMap<String, String>) {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if key.is_empty() {
                continue;
            }
            target.insert(key.to_string(), unescape_unicode(value.trim()));
        }
    }
}

/// Loads the bundle for `lang`: English first, then the selected language.
pub fn load_bundle(lang: SupportedLanguage) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    load_into(bundle_text(SupportedLanguage::EnUs), &mut map);
    if lang != SupportedLanguage::EnUs {
        load_into(bundle_text(lang), &mut map);
    }
    map
}

/// Replaces `{0}`, `{1}`, ... placeholders with the given arguments.
pub fn format_message(pattern: &str, args: &[String]) -> String {
    if args.is_empty() {
        return pattern.to_string();
    }
    let mut out = String::with_capacity(pattern.len());
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            let mut digits = String::new();
            while j < chars.len() && chars[j].is_ascii_digit() {
                digits.push(chars[j]);
                j += 1;
            }
            if !digits.is_empty() && j < chars.len() && chars[j] == '}' {
                if let Ok(index) = digits.parse::<usize>() {
                    if let Some(arg) = args.get(index) {
                        out.push_str(arg);
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Localized text provider bound to one language.
#[derive(Clone, Debug)]
pub struct Localizer {
    pub language: SupportedLanguage,
    bundle: BTreeMap<String, String>,
}

impl Localizer {
    pub fn new(language: SupportedLanguage) -> Self {
        Localizer {
            language,
            bundle: load_bundle(language),
        }
    }

    pub fn set_language(&mut self, language: SupportedLanguage) {
        self.language = language;
        self.bundle = load_bundle(language);
    }

    pub fn bundle(&self) -> &BTreeMap<String, String> {
        &self.bundle
    }

    /// Translated text, or the key itself when missing.
    pub fn text(&self, key: &str) -> String {
        self.bundle.get(key).cloned().unwrap_or_else(|| key.to_string())
    }

    /// Translated text formatted with `{0}`, `{1}`... arguments.
    pub fn text_args(&self, key: &str, args: &[String]) -> String {
        let pattern = self.bundle.get(key).map(String::as_str).unwrap_or(key);
        format_message(pattern, args)
    }

    /// Translated text, or `fallback` when the key is missing.
    pub fn text_or(&self, key: &str, fallback: &str) -> String {
        self.bundle.get(key).cloned().unwrap_or_else(|| fallback.to_string())
    }

    /// Localized display label for a dock item. Built-in items are localized;
    /// program and folder items keep their user-given label.
    pub fn dock_item_label(&self, item: &DockItem) -> String {
        match item {
            DockItem::Settings(_) => self.text("dockItem.settings"),
            DockItem::Separator(_) => self.text_or("dockItem.separator", "Separator"),
            DockItem::WindowsModule(m) => match m.module.as_str() {
                "start" => self.text("windowsModule.startMenu"),
                "mypc" => self.text("windowsModule.myComputer"),
                "trash" => self.text("windowsModule.recycleBin"),
                "ctrlpnl" => self.text("windowsModule.controlPanel"),
                "pconfig" => self.text("windowsModule.settings"),
                _ => m.label.clone(),
            },
            other => other.label().to_string(),
        }
    }
}

/// Static helper for bootstrap contexts (e.g. the single-instance dialog).
pub fn bootstrap_text(language: SupportedLanguage, key: &str) -> String {
    let bundle = load_bundle(language);
    bundle.get(key).cloned().unwrap_or_else(|| key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProgramItem, WindowsModuleItem};

    #[test]
    fn localizes_built_in_items_but_keeps_program_labels_untouched() {
        let mut loc = Localizer::new(SupportedLanguage::EnUs);
        assert_eq!(loc.dock_item_label(&DockItem::Settings(Default::default())), "Settings");
        assert_eq!(
            loc.dock_item_label(&DockItem::WindowsModule(WindowsModuleItem::new("Start Menu", "start"))),
            "Start Menu"
        );
        assert_eq!(
            loc.dock_item_label(&DockItem::WindowsModule(WindowsModuleItem::new("Control Panel", "ctrlpnl"))),
            "Control Panel"
        );
        assert_eq!(
            loc.dock_item_label(&DockItem::Program(ProgramItem::new("Discord", r"C:\Discord.exe"))),
            "Discord"
        );
        loc.set_language(SupportedLanguage::PtBr);
        assert_eq!(loc.dock_item_label(&DockItem::Settings(Default::default())), "Configurações");
        assert_eq!(
            loc.dock_item_label(&DockItem::WindowsModule(WindowsModuleItem::new("Control Panel", "ctrlpnl"))),
            "Painel de Controle"
        );
        assert_eq!(
            loc.dock_item_label(&DockItem::Program(ProgramItem::new("Discord", r"C:\Discord.exe"))),
            "Discord"
        );
    }

    #[test]
    fn language_selector_uses_native_language_names() {
        assert_eq!(SupportedLanguage::EnUs.native_name(), "English");
        assert_eq!(SupportedLanguage::PtBr.native_name(), "Português (Brasil)");
    }

    #[test]
    fn every_supported_language_has_a_translation_bundle() {
        for lang in SupportedLanguage::ALL {
            let map = load_bundle(lang);
            let window_title = map.get("settings.window.title").cloned().unwrap_or_default();
            let module_title = map.get("windowsModule.modal.title").cloned().unwrap_or_default();
            let start = map.get("windowsModule.startMenu").cloned().unwrap_or_default();
            assert!(!window_title.trim().is_empty(), "settings.window.title for {lang:?}");
            assert!(!module_title.trim().is_empty(), "windowsModule.modal.title for {lang:?}");
            assert_ne!(window_title, "settings.window.title");
            assert_ne!(module_title, "windowsModule.modal.title");
            assert_ne!(start, "windowsModule.startMenu");
            for key in [
                "contextMenu.emptyRecycleBin",
                "settings.positioning.monitor.title",
                "settings.positioning.monitor.helper",
                "settings.positioning.monitor.display",
                "settings.positioning.monitor.primary",
                "settings.general.hideSettingsItem",
                "settings.general.hideSettingsItem.helper",
                "settings.items.hiddenOnDock",
                "settings.docks.label",
                "settings.docks.name",
                "settings.docks.add",
                "settings.docks.remove",
                "settings.docks.scope.helper",
                "settings.docks.remove.title",
                "settings.docks.remove.message",
                "settings.docks.remove.confirm",
                "settings.general.application",
                "settings.general.thisDock",
            ] {
                let text = map.get(key).cloned().unwrap_or_default();
                assert!(!text.trim().is_empty(), "{key} for {lang:?}");
                assert_ne!(text, key, "{key} for {lang:?}");
            }
        }
    }

    #[test]
    fn formats_arguments() {
        let loc = Localizer::new(SupportedLanguage::EnUs);
        let msg = loc.text_args(
            "dialog.programNotFound.message",
            &["Editor".into(), r"C:\tools\Editor.exe".into()],
        );
        assert_eq!(msg, r#"The program "Editor" was not found: C:\tools\Editor.exe"#);
        assert_eq!(format_message("a {0} b {1} {0}", &["x".into(), "y".into()]), "a x b y x");
        assert_eq!(format_message("no args {", &[]), "no args {");
    }
}
