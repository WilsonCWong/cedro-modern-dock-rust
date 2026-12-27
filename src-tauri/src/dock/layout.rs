//! Dock layout computation (DIPs) shared by rendering, hit testing, preview
//! anchoring and drag-reorder. Mirrors the original Avalonia layout: a padded
//! rounded bar containing item buttons (icon + reserved indicator slot),
//! separators, an automatic separator before running apps, and running app
//! buttons; transparent headroom around the bar leaves room for hover zoom
//! and the theme shadow.

use crate::localization::Localizer;
use crate::model::{DockItem, DockModel};
use crate::theme::LoadedTheme;
use crate::theme_render::{
    self, DockSurface, IndicatorGeometry, ItemVisualStyle, PopupTheme, SeparatorGeometry,
};

#[derive(Clone, Debug)]
pub struct DockSnapshot {
    pub model: DockModel,
    pub theme: LoadedTheme,
    pub surface: DockSurface,
    pub style: ItemVisualStyle,
    pub popup: PopupTheme,
    pub loc: Localizer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectD {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl RectD {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        RectD { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(&self, dx: f64, dy: f64) -> RectD {
        RectD::new(self.x + dx, self.y + dy, self.w - dx * 2.0, self.h - dy * 2.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Pinned(usize),
    Running(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    /// A clickable icon button (pinned non-separator item or running app).
    Button,
    /// A separator (user-added pinned separator or the automatic running-apps separator).
    Separator { auto: bool },
}

#[derive(Clone, Debug)]
pub struct LayoutItem {
    /// `None` only for the automatic separator before the running apps.
    pub slot: Option<Slot>,
    pub kind: LayoutKind,
    /// Hit rectangle (button rect, or the stretched separator root), bar-local DIPs.
    pub rect: RectD,
    /// Separator slot rect (centered inside the root), bar-local DIPs.
    pub slot_rect: RectD,
}

#[derive(Clone, Debug)]
pub struct DockLayout {
    pub vertical: bool,
    pub scale: f64,
    pub headroom_dip: i32,
    pub headroom_px: i32,
    pub bar_w: f64,
    pub bar_h: f64,
    pub win_w_dip: f64,
    pub win_h_dip: f64,
    pub win_w_px: i32,
    pub win_h_px: i32,
    pub items: Vec<LayoutItem>,
    pub has_running: bool,
    pub icon_size: f64,
    pub spacing: f64,
    pub padding: f64,
    pub button_w: f64,
    pub button_h: f64,
    pub indicator: IndicatorGeometry,
    pub separator: SeparatorGeometry,
}

impl DockLayout {
    /// Item under a bar-local DIP point.
    pub fn hit_test(&self, x: f64, y: f64) -> Option<&LayoutItem> {
        // Later items are drawn on top; iterate in reverse.
        self.items.iter().rev().find(|it| it.rect.contains(x, y))
    }

    pub fn find_slot(&self, slot: Slot) -> Option<&LayoutItem> {
        self.items.iter().find(|it| it.slot == Some(slot))
    }

    /// Content center (button center) of the content stack for a button item.
    pub fn button_center(&self, item: &LayoutItem) -> (f64, f64) {
        item.rect.center()
    }
}

/// Computes the full dock layout for the given model snapshot, pinned item
/// count and running-app count. `scale` is the DPI scale (physical px per DIP).
pub fn compute_layout(snapshot: &DockSnapshot, pinned: &[DockItem], running_count: usize, scale: f64) -> DockLayout {
    let model = &snapshot.model;
    let vertical = model.vertical_dock;
    let icon_size = (model.icons_size.max(1)) as f64;
    let spacing = model.spacing_between_icons.max(0) as f64;
    let style: &ItemVisualStyle = &snapshot.style;
    let padding = snapshot.surface.padding as f64;
    let indicator = theme_render::indicator_geometry(&style.indicator, icon_size);
    let separator = theme_render::separator_geometry(&style.separator, icon_size, vertical);
    let button_w = icon_size + 8.0;
    let button_h = icon_size + 3.0 + indicator.slot_height + 8.0;

    let has_running = running_count > 0;
    let sep_w = separator.slot_width;
    let sep_h = separator.slot_height;

    // First pass: measure along/cross extents of every child.
    enum Child<'a> {
        Pinned(usize, &'a DockItem),
        AutoSeparator,
        Running,
    }
    let mut children: Vec<Child> = Vec::new();
    for (i, item) in pinned.iter().enumerate() {
        children.push(Child::Pinned(i, item));
    }
    if has_running {
        children.push(Child::AutoSeparator);
        for _ in 0..running_count {
            children.push(Child::Running);
        }
    }

    let gap_count = children.len().saturating_sub(1);
    let mut content_along = 0.0f64;
    let mut content_cross = 0.0f64;
    for (idx, child) in children.iter().enumerate() {
        if idx > 0 {
            content_along += spacing;
        }
        let (along, cross) = match child {
            Child::Pinned(_, item) if item.is_separator() => {
                if vertical { (sep_h, sep_w) } else { (sep_w, sep_h) }
            }
            Child::Pinned(..) | Child::Running => {
                if vertical { (button_h, button_w) } else { (button_w, button_h) }
            }
            Child::AutoSeparator => {
                if vertical { (sep_h, sep_w) } else { (sep_w, sep_h) }
            }
        };
        content_along += along;
        content_cross = content_cross.max(cross);
    }
    let _ = gap_count;

    let (bar_w, bar_h) = if vertical {
        (content_cross + 2.0 * padding, content_along + 2.0 * padding)
    } else {
        (content_along + 2.0 * padding, content_cross + 2.0 * padding)
    };
    let headroom_dip = theme_render::zoom_headroom(model.icons_size.max(1), style.hover_zoom, snapshot.surface.shadow_extent);
    let win_w_dip = bar_w + 2.0 * headroom_dip as f64;
    let win_h_dip = bar_h + 2.0 * headroom_dip as f64;
    let win_w_px = ((win_w_dip * scale).round() as i32).max(1);
    let win_h_px = ((win_h_dip * scale).round() as i32).max(1);
    let headroom_px = (headroom_dip as f64 * scale).round() as i32;

    // Second pass: place items.
    let mut items = Vec::with_capacity(children.len());
    let mut pos = 0.0f64;
    for (idx, child) in children.iter().enumerate() {
        if idx > 0 {
            pos += spacing;
        }
        match child {
            Child::Pinned(i, item) if item.is_separator() => {
                let (along, cross) = if vertical { (sep_h, sep_w) } else { (sep_w, sep_h) };
                let root = if vertical {
                    RectD::new(padding, padding + pos, content_cross, along)
                } else {
                    RectD::new(padding + pos, padding, along, content_cross)
                };
                let slot_rect = if vertical {
                    RectD::new(root.x + (content_cross - cross) / 2.0, root.y, cross, along)
                } else {
                    RectD::new(root.x, root.y + (content_cross - cross) / 2.0, along, cross)
                };
                items.push(LayoutItem {
                    slot: Some(Slot::Pinned(*i)),
                    kind: LayoutKind::Separator { auto: false },
                    rect: root,
                    slot_rect,
                });
                pos += along;
            }
            Child::AutoSeparator => {
                let (along, cross) = if vertical { (sep_h, sep_w) } else { (sep_w, sep_h) };
                let root = if vertical {
                    RectD::new(padding, padding + pos, content_cross, along)
                } else {
                    RectD::new(padding + pos, padding, along, content_cross)
                };
                let slot_rect = if vertical {
                    RectD::new(root.x + (content_cross - cross) / 2.0, root.y, cross, along)
                } else {
                    RectD::new(root.x, root.y + (content_cross - cross) / 2.0, along, cross)
                };
                items.push(LayoutItem {
                    slot: None,
                    kind: LayoutKind::Separator { auto: true },
                    rect: root,
                    slot_rect,
                });
                pos += along;
            }
            Child::Pinned(i, _) => {
                // Buttons fill the cross extent; rect == button size.
                let rect = if vertical {
                    RectD::new(padding + (content_cross - button_w) / 2.0, padding + pos, button_w, button_h)
                } else {
                    RectD::new(padding + pos, padding + (content_cross - button_h) / 2.0, button_w, button_h)
                };
                items.push(LayoutItem {
                    slot: Some(Slot::Pinned(*i)),
                    kind: LayoutKind::Button,
                    slot_rect: rect,
                    rect,
                });
                pos += if vertical { button_h } else { button_w };
            }
            Child::Running => {
                // Derived from the child order.
                let running_index = children[..idx].iter().filter(|c| matches!(c, Child::Running)).count();
                let rect = if vertical {
                    RectD::new(padding + (content_cross - button_w) / 2.0, padding + pos, button_w, button_h)
                } else {
                    RectD::new(padding + pos, padding + (content_cross - button_h) / 2.0, button_w, button_h)
                };
                items.push(LayoutItem {
                    slot: Some(Slot::Running(running_index)),
                    kind: LayoutKind::Button,
                    slot_rect: rect,
                    rect,
                });
                pos += if vertical { button_h } else { button_w };
            }
        }
    }

    DockLayout {
        vertical,
        scale,
        headroom_dip,
        headroom_px,
        bar_w,
        bar_h,
        win_w_dip,
        win_h_dip,
        win_w_px,
        win_h_px,
        items,
        has_running,
        icon_size,
        spacing,
        padding,
        button_w,
        button_h,
        indicator,
        separator,
    }
}

/// Computes the insertion index for drag-reorder / file drop: the number of
/// pinned items whose center lies before `pos` (bar-local DIPs, excluding
/// `exclude` visual index).
pub fn insertion_index(layout: &DockLayout, pos: (f64, f64), exclude_visual: Option<usize>) -> usize {
    let mut index = 0usize;
    let p = if layout.vertical { pos.1 } else { pos.0 };
    for item in &layout.items {
        let Some(Slot::Pinned(visual)) = item.slot else { continue };
        if exclude_visual == Some(visual) {
            continue;
        }
        let (cx, cy) = item.rect.center();
        let c = if layout.vertical { cy } else { cx };
        if c < p {
            index += 1;
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigRepository;
    use crate::core::AppCore;
    use crate::model::{DockItem, ProgramItem, SettingsItem, SupportedLanguage};
    use crate::theme::{FileSystemThemeRepository, ThemeService};
    use crate::localization::Localizer;
    use std::path::PathBuf;

    fn snapshot(model: DockModel) -> DockSnapshot {
        let dir: PathBuf = std::env::temp_dir().join(format!("CedroRustLayoutTest_{}", std::process::id()));
        let themes = ThemeService::new(FileSystemThemeRepository::new(dir.join("Themes")));
        let theme = themes.active_theme("cedro");
        let surface = crate::theme_render::build_surface(&theme, &model);
        let style = crate::theme_render::build_item_style(&theme);
        let popup = crate::theme_render::build_popup_theme(&theme);
        DockSnapshot {
            loc: Localizer::new(SupportedLanguage::EnUs),
            model,
            theme,
            surface,
            style,
            popup,
        }
    }

    fn default_items() -> Vec<DockItem> {
        vec![DockItem::Settings(SettingsItem::default())]
    }

    #[test]
    fn single_settings_item_layout() {
        // Defaults: iconsSize 24, spacing 0, padding 10, indicator dot size 4, cedro zoom 1.3.
        let snap = snapshot(DockModel::default());
        let items = default_items();
        let l = compute_layout(&snap, &items, 0, 1.0);
        // Button: 24 + 8 = 32 wide; 24 + 3 + 4 + 8 = 39 high (slot reserved even though opacity 0).
        assert_eq!(l.button_w, 32.0);
        assert_eq!(l.button_h, 39.0);
        assert_eq!((l.bar_w, l.bar_h), (52.0, 59.0));
        assert_eq!(l.headroom_dip, 4); // round(24 * 0.3 / 2) = 4 (cedro zoom 1.3, no theme shadow margin)
        assert_eq!(l.items.len(), 1);
        let it = &l.items[0];
        assert_eq!(it.slot, Some(Slot::Pinned(0)));
        assert_eq!(it.rect, RectD::new(10.0, 10.0, 32.0, 39.0));
        assert_eq!((l.win_w_px, l.win_h_px), (l.win_w_dip.round() as i32, l.win_h_dip.round() as i32));
        let _ = ConfigRepository::new(dir_of("x"));
    }

    fn dir_of(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("CedroRustLayoutTmp_{}_{}", tag, std::process::id()))
    }

    #[test]
    fn running_apps_add_separator_and_buttons() {
        let mut model = DockModel::default();
        model.spacing_between_icons = 5;
        let snap = snapshot(model);
        let items = default_items();
        let l = compute_layout(&snap, &items, 2, 1.0);
        // children: [settings button 32] gap5 [auto sep 22] gap5 [run1 32] gap5 [run2 32]
        // content_along = 32+5+22+5+32+5+32 = 133; bar_w = 153
        assert_eq!(l.bar_w, 133.0 + 20.0);
        assert!(l.has_running);
        assert_eq!(l.items.len(), 4);
        assert_eq!(l.items[1].kind, LayoutKind::Separator { auto: true });
        assert_eq!(l.items[1].slot, None);
        // Separator slot centered across the 39-high content: y = 10 + (39-24)/2 = 17.5
        assert!((l.items[1].slot_rect.y - 17.5).abs() < 1e-9);
        assert_eq!(l.items[1].slot_rect.w, 22.0);
        assert_eq!(l.items[1].slot_rect.h, 24.0);
        // Running buttons appended after the separator.
        assert_eq!(l.items[2].slot, Some(Slot::Running(0)));
        assert_eq!(l.items[3].slot, Some(Slot::Running(1)));
        let x_set = l.items[0].rect.x;
        assert_eq!(x_set, 10.0);
        assert_eq!(l.items[2].rect.x, 10.0 + 32.0 + 5.0 + 22.0 + 5.0);
    }

    #[test]
    fn vertical_dock_swaps_axes() {
        let mut model = DockModel::default();
        model.vertical_dock = true;
        let snap = snapshot(model);
        let items = default_items();
        let l = compute_layout(&snap, &items, 0, 1.0);
        assert_eq!((l.bar_w, l.bar_h), (52.0, 59.0));
        let it = &l.items[0];
        assert_eq!(it.rect, RectD::new(10.0, 10.0, 32.0, 39.0));
        let mut model2 = DockModel::default();
        model2.vertical_dock = true;
        let snap2 = snapshot(model2);
        let l2 = compute_layout(&snap2, &items, 1, 2.0); // 200% DPI
        // button 32x39, gap 0, sep 24x22, running button 32x39 -> content_along=100, content_cross=32
        assert_eq!(l2.bar_w, 32.0 + 20.0);
        assert_eq!(l2.bar_h, 100.0 + 20.0);
        assert_eq!(l2.items[1].slot_rect.x, 10.0 + (32.0 - 24.0) / 2.0);
        assert_eq!(l2.items[1].slot_rect.w, 24.0);
        assert_eq!(l2.items[1].slot_rect.h, 22.0);
        assert_eq!(l2.win_w_px, ((l2.win_w_dip) * 2.0).round() as i32);
    }

    #[test]
    fn insertion_index_counts_centers_before_pointer() {
        let snap = snapshot(DockModel::default());
        let items = vec![
            DockItem::Settings(SettingsItem::default()),
            DockItem::Program(ProgramItem::new("A", "a.exe")),
            DockItem::Program(ProgramItem::new("B", "b.exe")),
        ];
        let l = compute_layout(&snap, &items, 0, 1.0);
        // centers x: 26, 58, 90
        assert_eq!(insertion_index(&l, (0.0, 0.0), None), 0);
        assert_eq!(insertion_index(&l, (25.0, 0.0), None), 0);
        assert_eq!(insertion_index(&l, (27.0, 0.0), None), 1);
        assert_eq!(insertion_index(&l, (100.0, 0.0), None), 3);
        // Excluding item 1 shifts the others: remaining centers 26, 90
        assert_eq!(insertion_index(&l, (60.0, 0.0), Some(1)), 1);
    }

    #[test]
    fn hit_test_finds_buttons_and_separators() {
        let snap = snapshot(DockModel::default());
        let items = vec![DockItem::Separator(Default::default()), DockItem::Settings(SettingsItem::default())];
        let l = compute_layout(&snap, &items, 0, 1.0);
        // separator root: x 10..32, y 10..49; button: x 32..64, y 10..49
        assert_eq!(l.hit_test(15.0, 20.0).unwrap().slot, Some(Slot::Pinned(0)));
        assert_eq!(l.hit_test(40.0, 20.0).unwrap().slot, Some(Slot::Pinned(1)));
        assert!(l.hit_test(5.0, 5.0).is_none());
        assert!(l.hit_test(70.0, 20.0).is_none());
    }

    #[test]
    fn core_snapshot_builder() {
        let dir = dir_of("core");
        let _ = std::fs::remove_dir_all(&dir);
        let mut core = AppCore::with_paths(dir.join("config.json"), dir.join("Themes"), dir.join("iconsCache"));
        let dock_id = core.default_dock_id();
        core.add_item(dock_id, DockItem::Program(ProgramItem::new("A", "a.exe")));
        let model = core.dock(dock_id).cloned().unwrap();
        let snap = DockSnapshot {
            theme: core.active_theme(),
            surface: core.surface_for(&model),
            style: core.item_style(),
            popup: core.popup_theme(),
            loc: core.loc.clone(),
            model,
        };
        let l = compute_layout(&snap, &snap.model.items, 0, 1.0);
        assert_eq!(l.items.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
