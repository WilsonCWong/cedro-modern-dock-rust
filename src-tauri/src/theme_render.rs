//! Converts a `LoadedTheme` plus the user's settings into render-ready values:
//! dock surface, item visual style (zoom, indicator, separators), and popup
//! colors. Values the theme leaves out fall back to the user's appearance
//! settings (Cedro behavior).

use crate::model::{DockModel, HorizontalAnchor, VerticalAnchor};
use crate::theme::{LoadedTheme, ThemeColor};

pub const DEFAULT_HOVER_ZOOM: f64 = 1.3;

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceBackground {
    Solid(ThemeColor),
    Gradient { stops: Vec<ThemeColor>, angle_deg: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadowSpec {
    pub color: ThemeColor,
    pub blur: f64,
    pub spread: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

/// Everything the dock bar needs to draw itself for a theme (DIPs).
#[derive(Clone, Debug)]
pub struct DockSurface {
    pub background: SurfaceBackground,
    pub base_color: ThemeColor,
    pub opacity: f64,
    pub corner_radius: i32,
    pub padding: i32,
    pub border_color: Option<ThemeColor>,
    pub border_thickness: f64,
    pub highlight: Option<ThemeColor>,
    pub shadow: Option<ShadowSpec>,
    pub shadow_extent: f64,
    pub skin_path: Option<std::path::PathBuf>,
    pub skin_slice: [f64; 4],
    pub skin_opacity: f64,
    pub accent: ThemeColor,
}

impl DockSurface {
    /// `"r, g, b"` used by the preview popup row background.
    pub fn preview_color_rgb(&self) -> String {
        format!("{}, {}, {}", self.base_color.r, self.base_color.g, self.base_color.b)
    }
    /// Alpha of the row background, clamped so previews stay readable.
    pub fn preview_opacity(&self) -> f64 {
        (self.base_color.a as f64 / 255.0 * self.opacity).clamp(0.35, 1.0)
    }
    pub fn highlight_thickness(&self) -> f64 {
        1.0
    }
}

#[derive(Clone, Debug)]
pub struct IndicatorStyle {
    /// dot | line | pill | glow | image | none
    pub kind: String,
    pub size: f64,
    pub color: ThemeColor,
    pub image_path: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug)]
pub struct SeparatorStyle {
    /// classic | line | dots | image | space
    pub kind: String,
    pub color: ThemeColor,
    pub thickness: f64,
    pub image_path: Option<std::path::PathBuf>,
    pub image_vertical_path: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug)]
pub struct ItemVisualStyle {
    pub hover_zoom: f64,
    pub indicator: IndicatorStyle,
    pub separator: SeparatorStyle,
}

impl Default for ItemVisualStyle {
    fn default() -> Self {
        ItemVisualStyle {
            hover_zoom: DEFAULT_HOVER_ZOOM,
            indicator: IndicatorStyle {
                kind: "dot".into(),
                size: 4.0,
                color: ThemeColor::white(),
                image_path: None,
            },
            separator: SeparatorStyle {
                kind: "classic".into(),
                color: ThemeColor::new(0x66, 0xFF, 0xFF, 0xFF),
                thickness: 1.0,
                image_path: None,
                image_vertical_path: None,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct MenuColors {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub secondary: ThemeColor,
    pub hover: ThemeColor,
    pub hover_pressed: ThemeColor,
    pub accent: ThemeColor,
    pub border: ThemeColor,
    pub danger: ThemeColor,
    pub danger_hover: ThemeColor,
    pub separator: ThemeColor,
    pub disabled: ThemeColor,
    pub radius: i32,
    pub item_radius: i32,
}

#[derive(Clone, Debug)]
pub struct TooltipColors {
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub border: ThemeColor,
    pub radius: i32,
}

#[derive(Clone, Debug)]
pub struct PopupTheme {
    pub menu: MenuColors,
    pub tooltip: TooltipColors,
}

fn parse_or(text: Option<&str>, fallback: ThemeColor) -> ThemeColor {
    text.and_then(ThemeColor::try_parse).unwrap_or(fallback)
}

/// Popup backgrounds are drawn fully opaque: even a 98% alpha lets windows
/// behind bleed through menu text.
fn readable(c: ThemeColor) -> ThemeColor {
    ThemeColor::from_rgb(c.r, c.g, c.b)
}

fn user_transparency_percent(model: &DockModel) -> f64 {
    ((model.dock_transparency * 100.0) as i32) as f64 / 100.0
}

pub fn build_surface(theme: &LoadedTheme, model: &DockModel) -> DockSurface {
    let dock = theme.manifest.dock.as_ref();
    let user_color = parse_or(Some(&model.dock_color_rgb), ThemeColor::black());
    let theme_owns_background = dock.map(|d| d.background.is_some() || d.gradient.is_some()).unwrap_or(false);
    // A theme that defines its colors defines their alpha too; the user's
    // transparency slider only drives backgrounds the theme leaves open.
    let opacity = dock.and_then(|d| d.opacity).unwrap_or(if theme_owns_background {
        1.0
    } else {
        user_transparency_percent(model)
    });

    let (background, base_color) = if let Some(stops) = dock.and_then(|d| d.gradient.as_ref()).filter(|g| g.len() >= 2) {
        let colors: Vec<ThemeColor> = stops.iter().map(|s| parse_or(Some(s), ThemeColor::black())).collect();
        let base = colors[colors.len() / 2];
        let angle = dock.and_then(|d| d.gradient_angle).unwrap_or(90.0);
        (SurfaceBackground::Gradient { stops: colors, angle_deg: angle }, base)
    } else {
        let base = dock
            .and_then(|d| d.background.as_deref())
            .map(|s| parse_or(Some(s), user_color))
            .unwrap_or(user_color);
        (SurfaceBackground::Solid(base), base)
    };

    let radius = dock.and_then(|d| d.corner_radius).unwrap_or(model.dock_border_rounding);
    let padding = dock.and_then(|d| d.padding).unwrap_or(model.dock_padding.clamp(0, 30));
    let border_thickness = if dock.and_then(|d| d.border_color.as_ref()).is_some() {
        dock.and_then(|d| d.border_thickness).unwrap_or(1.0)
    } else {
        0.0
    };
    let border_color = dock
        .and_then(|d| d.border_color.as_deref())
        .map(|s| parse_or(Some(s), ThemeColor::transparent()));
    let highlight = dock.and_then(|d| d.highlight.as_deref()).map(|s| parse_or(Some(s), ThemeColor::transparent()));

    let mut shadow = None;
    let mut extent = 0.0;
    if let Some(s) = dock.and_then(|d| d.shadow.as_ref())
        && let Some(color_text) = s.color.as_deref()
    {
        let spec = ShadowSpec {
            color: parse_or(Some(color_text), ThemeColor::transparent()),
            blur: s.blur.unwrap_or(16.0),
            spread: s.spread.unwrap_or(0.0),
            offset_x: s.offset_x.unwrap_or(0.0),
            offset_y: s.offset_y.unwrap_or(4.0),
        };
        extent = (spec.blur + spec.spread.max(0.0) + spec.offset_x.abs().max(spec.offset_y.abs())).ceil();
        shadow = Some(spec);
    }

    let mut skin_path = None;
    let mut slice = [0.0; 4];
    if let Some(img) = dock.and_then(|d| d.image.as_ref())
        && let Some(path) = theme.resolve_file(img.path.as_deref())
    {
        match image::image_dimensions(&path) {
            Ok((w, h)) => {
                skin_path = Some(path);
                slice = match &img.slice {
                    Some(sl) if sl.len() == 4 => [sl[0], sl[1], sl[2], sl[3]],
                    _ => {
                        let third = (w.min(h) as f64 / 3.0).floor();
                        [third, third, third, third]
                    }
                };
            }
            Err(_) => { /* unreadable image: the skin falls back to no image */ }
        }
    }

    let accent = parse_or(theme.manifest.menu.as_ref().and_then(|m| m.accent.as_deref()), ThemeColor::new(0xFF, 0x4C, 0x9A, 0xFF));

    DockSurface {
        background,
        base_color,
        opacity,
        corner_radius: radius,
        padding,
        border_color,
        border_thickness,
        highlight,
        shadow,
        shadow_extent: extent,
        skin_path,
        skin_slice: slice,
        skin_opacity: dock.and_then(|d| d.image.as_ref()).and_then(|i| i.opacity).unwrap_or(1.0),
        accent,
    }
}

/// Hover zoom, indicator and separator settings for the shared item style.
pub fn build_item_style(theme: &LoadedTheme) -> ItemVisualStyle {
    let m = &theme.manifest;
    let hover_zoom = m.icons.as_ref().and_then(|i| i.hover_zoom).unwrap_or(DEFAULT_HOVER_ZOOM);

    let ind = m.indicator.as_ref();
    let indicator_image = if ind.and_then(|i| i.style.as_deref()) == Some("image") || ind.and_then(|i| i.image.as_ref()).is_some() {
        theme.resolve_file(ind.and_then(|i| i.image.as_deref()))
    } else {
        None
    };
    let mut indicator_kind = ind.and_then(|i| i.style.clone()).unwrap_or_else(|| "dot".to_string());
    // Image missing or unreadable: same fallback as the parser.
    if indicator_kind == "image" && indicator_image.is_none() {
        indicator_kind = "dot".to_string();
    }
    let indicator = IndicatorStyle {
        kind: indicator_kind,
        size: ind.and_then(|i| i.size).unwrap_or(4.0),
        color: parse_or(ind.and_then(|i| i.color.as_deref()), ThemeColor::white()),
        image_path: indicator_image,
    };

    let sep = m.separator.as_ref();
    let mut sep_kind = sep.and_then(|s| s.style.clone()).unwrap_or_else(|| "classic".to_string());
    let (image_path, image_vertical_path) = if sep_kind == "classic" {
        (None, None)
    } else {
        let image = theme.resolve_file(sep.and_then(|s| s.image.as_deref()));
        let vertical = theme.resolve_file(sep.and_then(|s| s.image_vertical.as_deref())).or_else(|| image.clone());
        if sep_kind == "image" && image.is_none() {
            sep_kind = "line".to_string();
        }
        (image, vertical)
    };
    let separator = SeparatorStyle {
        kind: sep_kind,
        color: parse_or(sep.and_then(|s| s.color.as_deref()), ThemeColor::new(0x66, 0xFF, 0xFF, 0xFF)),
        thickness: sep.and_then(|s| s.thickness).unwrap_or(1.0),
        image_path,
        image_vertical_path,
    };

    ItemVisualStyle { hover_zoom, indicator, separator }
}

/// Menu and tooltip colors published for the dock's native popups.
pub fn build_popup_theme(theme: &LoadedTheme) -> PopupTheme {
    let menu = theme.manifest.menu.as_ref();
    let tip = theme.manifest.tooltip.as_ref();

    // Menus and tooltips stay opaque whatever the theme says.
    let raw_menu_bg = parse_or(menu.and_then(|m| m.background.as_deref()), ThemeColor::new(0xFF, 0x1C, 0x1C, 0x20));
    let bg = readable(raw_menu_bg);
    let fg = parse_or(menu.and_then(|m| m.foreground.as_deref()), ThemeColor::new(0xFF, 0xF0, 0xF0, 0xF0));
    let secondary = parse_or(menu.and_then(|m| m.secondary_foreground.as_deref()), fg.with_alpha(0x99));
    let hover = parse_or(menu.and_then(|m| m.hover.as_deref()), fg.with_alpha(0x1F));
    let accent = parse_or(menu.and_then(|m| m.accent.as_deref()), ThemeColor::new(0xFF, 0x4C, 0x9A, 0xFF));
    let border = parse_or(menu.and_then(|m| m.border_color.as_deref()), fg.with_alpha(0x24));
    let danger = parse_or(menu.and_then(|m| m.danger.as_deref()), ThemeColor::new(0xFF, 0xFF, 0x6B, 0x6B));
    let radius = menu.and_then(|m| m.corner_radius).unwrap_or(10);
    let item_radius = (radius - 4).clamp(0, 8);
    let hover_pressed = ThemeColor::new(((hover.a as f64) * 1.6).min(255.0) as u8, hover.r, hover.g, hover.b);

    let menu_colors = MenuColors {
        background: bg,
        foreground: fg,
        secondary,
        hover,
        hover_pressed,
        accent,
        border,
        danger,
        danger_hover: ThemeColor::new(0x26, danger.r, danger.g, danger.b),
        separator: ThemeColor::new(0x1F, fg.r, fg.g, fg.b),
        disabled: ThemeColor::new(0x66, fg.r, fg.g, fg.b),
        radius,
        item_radius,
    };
    let tooltip = TooltipColors {
        background: readable(parse_or(tip.and_then(|t| t.background.as_deref()), raw_menu_bg)),
        foreground: parse_or(tip.and_then(|t| t.foreground.as_deref()), fg),
        border: parse_or(tip.and_then(|t| t.border_color.as_deref()), border),
        radius: tip.and_then(|t| t.corner_radius).unwrap_or(7),
    };
    PopupTheme { menu: menu_colors, tooltip }
}

// ---------------------------------------------------------------------------
// Geometry helpers shared by the dock renderer and the popup
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct IndicatorGeometry {
    pub is_shape: bool,
    pub is_image: bool,
    pub width: f64,
    pub height: f64,
    pub corner_radius: f64,
    pub slot_height: f64,
    /// Glow blur / spread (DIPs); zero when the style is not `glow`.
    pub glow_blur: f64,
    pub glow_spread: f64,
}

pub fn indicator_geometry(style: &IndicatorStyle, icon_size: f64) -> IndicatorGeometry {
    let s = style.size;
    let is_image = style.kind == "image" && style.image_path.is_some();
    let is_shape = !is_image && style.kind != "none";
    let mut g = IndicatorGeometry {
        is_shape,
        is_image,
        ..Default::default()
    };
    match style.kind.as_str() {
        "line" => {
            g.width = (icon_size * 0.42).round();
            g.height = (s * 0.6).round().max(2.0);
        }
        "pill" => {
            g.width = (s * 3.2).round();
            g.height = s;
        }
        "glow" => {
            g.width = s;
            g.height = s;
            g.glow_blur = s * 2.2;
            g.glow_spread = s * 0.35;
        }
        "image" if is_image => {
            g.width = (icon_size * 0.5).round();
            g.height = (s * 1.5).max(4.0);
        }
        "none" => {
            g.width = 0.0;
            g.height = 0.0;
        }
        _ => {
            // dot (and image fallback)
            g.width = s;
            g.height = s;
        }
    }
    g.corner_radius = g.width.min(g.height) / 2.0;
    g.slot_height = if style.kind == "none" { 0.0 } else { g.height };
    g
}

#[derive(Clone, Debug)]
pub struct SeparatorGeometry {
    pub slot_width: f64,
    pub slot_height: f64,
    pub is_image: bool,
    pub is_line: bool,
    pub is_dots: bool,
    pub line_width: f64,
    pub line_height: f64,
    pub dot_size: f64,
    /// Three dots stacked vertically (horizontal dock) or in a row (vertical dock).
    pub dots_vertical: bool,
}

pub fn separator_geometry(style: &SeparatorStyle, icon_size: f64, vertical_dock: bool) -> SeparatorGeometry {
    let is_image = style.kind == "classic" || style.kind == "image";
    let is_line = style.kind == "line";
    let is_dots = style.kind == "dots";
    let t = style.thickness;
    let along = match style.kind.as_str() {
        "classic" | "image" => 22.0,
        "line" => t + 14.0,
        "dots" => t + 15.0,
        _ => 18.0, // space
    };
    let across = icon_size;
    let (slot_width, slot_height) = if vertical_dock { (across, along) } else { (along, across) };
    let line_length = (icon_size * 0.72).round();
    let (line_width, line_height) = if vertical_dock { (line_length, t) } else { (t, line_length) };
    SeparatorGeometry {
        slot_width,
        slot_height,
        is_image,
        is_line,
        is_dots,
        line_width,
        line_height,
        dot_size: t + 2.0,
        dots_vertical: !vertical_dock,
    }
}

/// Tooltip placement: tooltips open toward the screen center, away from the
/// edge the dock sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooltipPlacement {
    Top,
    Bottom,
    Left,
    Right,
}

pub fn resolve_tooltip_placement(vertical_dock: bool, vertical_anchor: VerticalAnchor, horizontal_anchor: HorizontalAnchor) -> TooltipPlacement {
    if vertical_dock {
        if horizontal_anchor == HorizontalAnchor::Right {
            TooltipPlacement::Left
        } else {
            TooltipPlacement::Right
        }
    } else if vertical_anchor == VerticalAnchor::Top {
        TooltipPlacement::Bottom
    } else {
        TooltipPlacement::Top
    }
}

/// Distance between the hovered button's outer bounds and its tooltip: clears
/// the hover-zoomed icon, which grows past the button's bounds.
pub fn tooltip_gap(icon_size: f64, hover_zoom: f64) -> f64 {
    (icon_size * (hover_zoom - 1.0) / 2.0).ceil() + 6.0
}

/// Transparent space kept around the dock bar so a hover-zoomed icon and the
/// theme's drop shadow are not clipped by the window (DIPs).
pub fn zoom_headroom(icon_size: i32, hover_zoom: f64, shadow_extent: f64) -> i32 {
    let growth = (icon_size as f64 * (hover_zoom - 1.0) / 2.0).round();
    growth.max(shadow_extent) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{FileSystemThemeRepository, ThemeService};

    fn temp_service(tag: &str) -> (ThemeService, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("CedroRustRenderTest_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (ThemeService::new(FileSystemThemeRepository::new(dir.join("Themes"))), dir)
    }

    #[test]
    fn cedro_surface_uses_user_settings() {
        let (svc, dir) = temp_service("cedro");
        let theme = svc.active_theme("cedro");
        let mut model = DockModel::default();
        model.dock_color_rgb = "10, 20, 30, ".into();
        model.dock_transparency = 0.4;
        model.dock_border_rounding = 17;
        model.dock_padding = 6;
        let s = build_surface(&theme, &model);
        assert_eq!(s.background, SurfaceBackground::Solid(ThemeColor::from_rgb(10, 20, 30)));
        assert_eq!(s.opacity, 0.4);
        assert_eq!(s.corner_radius, 17);
        assert_eq!(s.padding, 6);
        assert!(s.border_color.is_none());
        assert_eq!(s.border_thickness, 0.0);
        assert!(s.shadow.is_none());
        assert_eq!(s.shadow_extent, 0.0);
        assert_eq!(s.preview_color_rgb(), "10, 20, 30");
        assert!((s.preview_opacity() - 0.4).abs() < 1e-9);
        assert_eq!(s.accent, ThemeColor::new(0xFF, 0x4C, 0x9A, 0xFF));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_owned_backgrounds_ignore_the_transparency_slider() {
        let (svc, dir) = temp_service("givre");
        let theme = svc.active_theme("givre");
        let mut model = DockModel::default();
        model.dock_transparency = 0.1;
        let s = build_surface(&theme, &model);
        assert_eq!(s.background, SurfaceBackground::Solid(ThemeColor::new(0xB8, 0xF4, 0xF4, 0xF7)));
        assert_eq!(s.opacity, 1.0);
        assert_eq!(s.corner_radius, 20);
        assert_eq!(s.border_thickness, 1.0);
        assert!(s.border_color.is_some());
        assert!(s.highlight.is_some());
        let shadow = s.shadow.clone().unwrap();
        assert_eq!(shadow.blur, 24.0);
        assert_eq!(shadow.offset_y, 6.0);
        assert_eq!(s.shadow_extent, 30.0);

        // With opacity set, the slider does not apply; opacity multiplies alpha.
        let cristal = svc.active_theme("cristal");
        let cs = build_surface(&cristal, &model);
        match cs.background {
            SurfaceBackground::Gradient { ref stops, angle_deg } => {
                assert_eq!(stops.len(), 3);
                assert_eq!(angle_deg, 90.0);
                assert_eq!(cs.base_color, stops[1]);
            }
            _ => panic!("expected gradient"),
        }
        let corail = build_surface(&svc.active_theme("corail"), &model);
        assert_eq!(corail.opacity, 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn item_style_and_popup_theme_defaults() {
        let (svc, dir) = temp_service("style");
        let theme = svc.active_theme("cedro");
        let style = build_item_style(&theme);
        assert_eq!(style.hover_zoom, 1.3);
        assert_eq!(style.indicator.kind, "dot");
        assert_eq!(style.indicator.size, 4.0);
        assert_eq!(style.separator.kind, "classic");
        let popup = build_popup_theme(&theme);
        assert_eq!(popup.menu.background, ThemeColor::from_rgb(0x1C, 0x1C, 0x20));
        assert_eq!(popup.menu.foreground, ThemeColor::from_rgb(0xF0, 0xF0, 0xF0));
        assert_eq!(popup.menu.secondary, ThemeColor::new(0xFF, 0x9A, 0x9A, 0xA2));
        assert_eq!(popup.menu.radius, 10);
        assert_eq!(popup.menu.item_radius, 6);
        assert_eq!(popup.tooltip.radius, 7);
        assert_eq!(popup.tooltip.background, ThemeColor::from_rgb(0x1F, 0x1F, 0x23));

        let ardoise = build_item_style(&svc.active_theme("ardoise"));
        assert_eq!(ardoise.hover_zoom, 1.25);
        assert_eq!(ardoise.separator.kind, "line");
        assert_eq!(ardoise.separator.thickness, 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn indicator_and_separator_geometry() {
        let mut style = IndicatorStyle { kind: "dot".into(), size: 4.0, color: ThemeColor::white(), image_path: None };
        let g = indicator_geometry(&style, 48.0);
        assert_eq!((g.width, g.height, g.slot_height, g.is_shape), (4.0, 4.0, 4.0, true));
        assert_eq!(g.corner_radius, 2.0);
        style.kind = "line".into();
        let g = indicator_geometry(&style, 48.0);
        assert_eq!((g.width, g.height), (20.0, 2.0));
        style.kind = "pill".into();
        style.size = 3.0;
        let g = indicator_geometry(&style, 48.0);
        assert_eq!((g.width, g.height), (10.0, 3.0));
        style.kind = "none".into();
        let g = indicator_geometry(&style, 48.0);
        assert_eq!((g.width, g.slot_height, g.is_shape), (0.0, 0.0, false));

        let sep = SeparatorStyle { kind: "line".into(), color: ThemeColor::white(), thickness: 2.0, image_path: None, image_vertical_path: None };
        let sg = separator_geometry(&sep, 48.0, false);
        assert_eq!((sg.slot_width, sg.slot_height, sg.line_width, sg.line_height), (16.0, 48.0, 2.0, 35.0));
        let sg = separator_geometry(&sep, 48.0, true);
        assert_eq!((sg.slot_width, sg.slot_height, sg.line_width, sg.line_height), (48.0, 16.0, 35.0, 2.0));
        let dots = SeparatorStyle { kind: "dots".into(), thickness: 2.0, ..sep.clone() };
        let dg = separator_geometry(&dots, 48.0, false);
        assert_eq!((dg.slot_width, dg.slot_height, dg.dot_size, dg.dots_vertical, dg.is_dots), (17.0, 48.0, 4.0, true, true));
        let cls = SeparatorStyle { kind: "classic".into(), thickness: 1.0, ..sep.clone() };
        let cg = separator_geometry(&cls, 48.0, false);
        assert_eq!((cg.slot_width, cg.slot_height, cg.is_image), (22.0, 48.0, true));
        let space = SeparatorStyle { kind: "space".into(), thickness: 1.0, ..sep.clone() };
        let sp = separator_geometry(&space, 48.0, false);
        assert_eq!((sp.slot_width, sp.slot_height), (18.0, 48.0));
    }

    #[test]
    fn tooltip_placement_and_headroom() {
        assert_eq!(resolve_tooltip_placement(false, VerticalAnchor::Top, HorizontalAnchor::Middle), TooltipPlacement::Bottom);
        assert_eq!(resolve_tooltip_placement(false, VerticalAnchor::Down, HorizontalAnchor::Middle), TooltipPlacement::Top);
        assert_eq!(resolve_tooltip_placement(true, VerticalAnchor::Top, HorizontalAnchor::Right), TooltipPlacement::Left);
        assert_eq!(resolve_tooltip_placement(true, VerticalAnchor::Top, HorizontalAnchor::Left), TooltipPlacement::Right);
        assert_eq!(tooltip_gap(48.0, 1.3), 14.0);
        assert_eq!(zoom_headroom(48, 1.3, 0.0), 7); // round(48*0.3/2) = 7
        assert_eq!(zoom_headroom(48, 1.3, 30.0), 30);
    }
}
