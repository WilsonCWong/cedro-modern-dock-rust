//! Renders the dock bar (background, skin, border, highlight, edit outline,
//! separators, icons with hover zoom and running indicators) into a
//! premultiplied RGBA pixmap in physical pixels.

use crate::dock::icon_cache::{IconCache, IconSource, SingleBitmap};
use crate::dock::layout::{DockLayout, DockSnapshot, LayoutKind, Slot};
use crate::model::{DockItem, WindowsModuleItem};
use crate::render::assets;
use crate::render::pixmap::*;
use crate::theme::ThemeColor;
use crate::theme_render::{SeparatorStyle, SurfaceBackground};
use tiny_skia::{FillRule, FilterQuality, Mask, Paint, Pattern, Pixmap, SpreadMode, Transform};

#[derive(Clone, Debug)]
pub struct IconRef {
    /// Cache key prefix identifying the source (e.g. "program:<exe>").
    pub id: String,
    pub source: IconSource,
}

pub struct DockScene<'a> {
    pub snapshot: &'a DockSnapshot,
    pub layout: &'a DockLayout,
    pub pinned_icons: &'a [Option<IconRef>],
    pub running_icons: &'a [Option<IconRef>],
    /// Per-slot animated hover/press scale: pinned entries followed by running entries.
    pub item_scales: &'a [f64],
    /// Per-slot animated indicator opacity: pinned entries followed by running entries.
    pub indicator_opacity: &'a [f64],
    pub dragging: Option<Slot>,
    pub tint: Option<[u8; 3]>,
}

impl DockScene<'_> {
    fn slot_index(&self, slot: Slot, pinned_len: usize) -> usize {
        match slot {
            Slot::Pinned(i) => i,
            Slot::Running(i) => pinned_len + i,
        }
    }
    fn scale_of(&self, slot: Slot, pinned_len: usize) -> f64 {
        self.item_scales.get(self.slot_index(slot, pinned_len)).copied().unwrap_or(1.0)
    }
    fn indicator_of(&self, slot: Slot, pinned_len: usize) -> f64 {
        self.indicator_opacity.get(self.slot_index(slot, pinned_len)).copied().unwrap_or(0.0)
    }
}

fn with_alpha(c: ThemeColor, factor: f64) -> ThemeColor {
    ThemeColor::new(((c.a as f64) * factor.clamp(0.0, 1.0)).round() as u8, c.r, c.g, c.b)
}

/// Top-edge highlight line: a 1-DIP line hugging the inside top edge of a
/// rounded rectangle (including its corner arcs).
fn draw_top_edge_line(dst: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, color: ThemeColor, thickness: f32) {
    if color.a == 0 || thickness <= 0.0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let Some(strip) = round_rect_path(x, y, w, thickness + 0.5, radius.min(thickness + 0.5)) else {
        return;
    };
    let Some(mut mask) = Mask::new(dst.width(), dst.height()) else {
        return;
    };
    mask.fill_path(&strip, FillRule::Winding, true, Transform::identity());
    let Some(line) = round_rect_path(x + thickness / 2.0, y + thickness / 2.0, w - thickness, h - thickness, (radius - thickness / 2.0).max(0.0)) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(sk_color(color));
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: thickness, ..Default::default() };
    dst.stroke_path(&line, &paint, &stroke, Transform::identity(), Some(&mask));
}

/// Draws one separator (classic / line / dots / image / space) inside `slot`
/// (bar-local physical pixels).
#[allow(clippy::too_many_arguments)]
fn draw_separator(scene_pixmap: &mut Pixmap, icons: &mut IconCache, style: &SeparatorStyle, icon_size_dip: f64, vertical_dock: bool, slot_x: f32, slot_y: f32, slot_w: f32, slot_h: f32, scale: f32) {
    match style.kind.as_str() {
        "line" => {
            let thickness = style.thickness as f32 * scale;
            let length = (icon_size_dip * 0.72).round() as f32 * scale;
            let (w, h) = if vertical_dock { (length, thickness) } else { (thickness, length) };
            let x = slot_x + (slot_w - w) / 2.0;
            let y = slot_y + (slot_h - h) / 2.0;
            fill_round_rect(scene_pixmap, x, y, w, h, 1.0 * scale, style.color);
        }
        "dots" => {
            let dot = (style.thickness + 2.0) as f32 * scale;
            let gap = 5.0 * scale;
            let cx = slot_x + slot_w / 2.0;
            let cy = slot_y + slot_h / 2.0;
            let total = dot * 3.0 + gap * 2.0;
            for i in 0..3 {
                let off = -total / 2.0 + dot / 2.0 + i as f32 * (dot + gap);
                let (dx, dy) = if vertical_dock { (cx + off, cy) } else { (cx, cy + off) };
                fill_circle(scene_pixmap, dx, dy, dot / 2.0, style.color);
            }
        }
        "space" => {}
        "image" | "classic" => {
            let icon_size = if vertical_dock { slot_w } else { slot_h };
            let (id, source) = if style.kind == "classic" {
                let file = if vertical_dock { "open-softwares-separator-2.png" } else { "open-softwares-separator-1.png" };
                (format!("asset:{file}"), IconSource::Asset(file.to_string()))
            } else {
                let path = if vertical_dock {
                    style.image_vertical_path.clone().or_else(|| style.image_path.clone())
                } else {
                    style.image_path.clone()
                };
                match path {
                    Some(p) => (format!("file:{}", p.display()), IconSource::File(p)),
                    None => {
                        // Missing image: behaves like a plain line.
                        let w = if vertical_dock { icon_size } else { style.thickness as f32 * scale };
                        let h = if vertical_dock { style.thickness as f32 * scale } else { icon_size };
                        fill_round_rect(scene_pixmap, slot_x + (slot_w - w) / 2.0, slot_y + (slot_h - h) / 2.0, w, h, 1.0, style.color);
                        return;
                    }
                }
            };
            let target = ((slot_w.max(slot_h)).round() as u32).clamp(16, 256);
            if let Some(img) = icons.get(&id, &source, None, target) {
                draw_bitmap_fit(scene_pixmap, img.as_ref().as_ref(), slot_x, slot_y, slot_w, slot_h, 1.0);
            }
        }
        _ => {}
    }
}

/// Renders the dock bar scene into `dst` (already sized to the window pixels).
pub fn render_dock(dst: &mut Pixmap, scene: &DockScene, icons: &mut IconCache, skin_cache: &mut SingleBitmap) {
    let snapshot = scene.snapshot;
    let layout = scene.layout;
    let s = layout.scale as f32;
    let ho = layout.headroom_px as f32;
    let bar_x = ho;
    let bar_y = ho;
    let bar_w = (layout.win_w_px as f32 - 2.0 * ho).max(1.0);
    let bar_h = (layout.win_h_px as f32 - 2.0 * ho).max(1.0);
    let surface = &snapshot.surface;
    let radius = surface.corner_radius as f32 * s;
    let pinned_len = scene.pinned_icons.len();

    // 1. Drop shadow.
    if let Some(shadow) = &surface.shadow {
        draw_box_shadow(dst, bar_x, bar_y, bar_w, bar_h, radius, shadow, layout.scale);
    }

    // 2. Background (color or gradient) with border and shadow.
    match &surface.background {
        SurfaceBackground::Solid(c) => {
            let fill = with_alpha(*c, surface.opacity);
            fill_round_rect(dst, bar_x, bar_y, bar_w, bar_h, radius, fill);
        }
        SurfaceBackground::Gradient { stops, angle_deg } => {
            let angle = (*angle_deg as f32) * std::f32::consts::PI / 180.0;
            let dx = angle.cos() / 2.0;
            let dy = angle.sin() / 2.0;
            let start = (bar_x + (0.5 - dx) * bar_w, bar_y + (0.5 - dy) * bar_h);
            let end = (bar_x + (0.5 + dx) * bar_w, bar_y + (0.5 + dy) * bar_h);
            let n = stops.len();
            let grad_stops: Vec<(f32, ThemeColor)> = stops
                .iter()
                .enumerate()
                .map(|(i, c)| (i as f32 / (n as f32 - 1.0), *c))
                .collect();
            fill_round_rect_gradient(dst, bar_x, bar_y, bar_w, bar_h, radius, &grad_stops, start, end, surface.opacity as f32);
        }
    }

    // Border (drawn inside the bar edge).
    if let Some(border) = surface.border_color
        && surface.border_thickness > 0.0
    {
        stroke_round_rect_inside(dst, bar_x, bar_y, bar_w, bar_h, radius, border, surface.border_thickness as f32 * s);
    }

    // 3. Optional 9-slice skin image.
    if let Some(skin) = skin_cache.get(surface.skin_path.as_deref()) {
        let slice = [
            surface.skin_slice[0] as f32 * s,
            surface.skin_slice[1] as f32 * s,
            surface.skin_slice[2] as f32 * s,
            surface.skin_slice[3] as f32 * s,
        ];
        draw_nine_slice(dst, skin.as_ref(), bar_x, bar_y, bar_w, bar_h, slice, surface.skin_opacity as f32);
    }

    // 4. Highlight along the top edge, inset by the border thickness.
    if let Some(hl) = surface.highlight {
        let margin = surface.border_thickness as f32 * s;
        let r = (radius - margin).max(0.0);
        draw_top_edge_line(dst, bar_x + margin, bar_y + margin, bar_w - 2.0 * margin, bar_h - 2.0 * margin, r, hl, 1.0 * s);
    }

    // 5. Edit mode outline (icons unlocked): dashed accent rounded rectangle.
    if !snapshot.model.icons_locked {
        let accent = surface.accent;
        stroke_round_rect_dashed(dst, bar_x, bar_y, bar_w, bar_h, radius, accent, 1.5 * s, &[4.5 * s, 3.0 * s], 0.0);
    }

    // 6. Items.
    for item in &layout.items {
        match item.kind {
            LayoutKind::Separator { .. } => {
                let sx = bar_x + item.slot_rect.x as f32 * s;
                let sy = bar_y + item.slot_rect.y as f32 * s;
                let sw = item.slot_rect.w as f32 * s;
                let sh = item.slot_rect.h as f32 * s;
                draw_separator(dst, icons, &snapshot.style.separator, layout.icon_size, layout.vertical, sx, sy, sw, sh, s);
            }
            LayoutKind::Button => {
                let Some(slot) = item.slot else { continue };
                let scale_item = scene.scale_of(slot, pinned_len) as f32;
                let opacity_item: f32 = if scene.dragging == Some(slot) { 0.5 } else { 1.0 };
                let (cx_dip, cy_dip) = item.rect.center();
                let cx = bar_x + cx_dip as f32 * s;
                let cy = bar_y + cy_dip as f32 * s;
                let icon_dip = layout.icon_size as f32;
                let slot_dip = layout.indicator.slot_height as f32;

                // Icon center offset inside the content stack (icon, 3 DIP gap, indicator slot).
                let icon_off_y = -((3.0 + slot_dip) / 2.0) * s * scale_item;
                let icon_cy = cy + icon_off_y;

                let icon_ref = match slot {
                    Slot::Pinned(i) => scene.pinned_icons.get(i).and_then(|o| o.clone()),
                    Slot::Running(i) => scene.running_icons.get(i).and_then(|o| o.clone()),
                };
                if let Some(icon_ref) = icon_ref {
                    let draw_px = icon_dip * s * scale_item;
                    let target = (icon_dip * s * (snapshot.style.hover_zoom as f32).max(1.0)).ceil() as u32;
                    if let Some(img) = icons.get(&icon_ref.id, &icon_ref.source, scene.tint, target) {
                        draw_bitmap_rect(dst, img.as_ref().as_ref(), cx - draw_px / 2.0, icon_cy - draw_px / 2.0, draw_px, draw_px, opacity_item, FilterQuality::Bilinear);
                    }
                }

                // Running indicator.
                let ind_alpha = scene.indicator_of(slot, pinned_len) as f32 * opacity_item;
                let g = &layout.indicator;
                if ind_alpha > 0.001 && (g.is_shape || g.is_image) && g.slot_height > 0.0 {
                    let ind_off_y = ((icon_dip + 3.0) / 2.0) * s * scale_item;
                    let icy = cy + ind_off_y;
                    let w = g.width as f32 * s * scale_item;
                    let h = g.height as f32 * s * scale_item;
                    let r = g.corner_radius as f32 * s * scale_item;
                    let color = with_alpha(snapshot.style.indicator.color, ind_alpha as f64);
                    if g.is_image {
                        if let Some(path) = &snapshot.style.indicator.image_path {
                            let id = format!("file:{}", path.display());
                            let target = (w.max(h)).ceil() as u32;
                            let src = IconSource::File(path.clone());
                            if let Some(img) = icons.get(&id, &src, None, target) {
                                draw_bitmap_fit(dst, img.as_ref().as_ref(), cx - w / 2.0, icy - h / 2.0, w, h, ind_alpha);
                            }
                        }
                    } else {
                        if g.glow_blur > 0.0 {
                            let glow = with_alpha(snapshot.style.indicator.color, ind_alpha as f64);
                            draw_blurred_round_rect(
                                dst,
                                cx - w / 2.0,
                                icy - h / 2.0,
                                w,
                                h,
                                r,
                                glow,
                                g.glow_blur as f32 * s,
                                g.glow_spread as f32 * s,
                            );
                        }
                        fill_round_rect(dst, cx - w / 2.0, icy - h / 2.0, w, h, r, color);
                    }
                }
            }
        }
    }
}

/// Composites the scene into `out` applying the discreet-mode whole-bar
/// opacity and scale around the bar's center.
pub fn compose_frame(out: &mut Pixmap, scene: &Pixmap, bar_center: (f32, f32), scale: f64, opacity: f64) {
    if (scale - 1.0).abs() < 1e-4 && (opacity - 1.0).abs() < 1e-4 {
        let len = out.data().len().min(scene.data().len());
        out.data_mut()[..len].copy_from_slice(&scene.data()[..len]);
        return;
    }
    if out.width() != scene.width() || out.height() != scene.height() {
        return;
    }
    // Start from a fully transparent frame.
    out.data_mut().fill(0);
    let sx = scale as f32;
    let cx = bar_center.0;
    let cy = bar_center.1;
    let transform = Transform::from_row(sx, 0.0, 0.0, sx, cx - cx * sx, cy - cy * sx);
    let shader = Pattern::new(scene.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, opacity.clamp(0.0, 1.0) as f32, transform);
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, out.width() as f32, out.height() as f32) {
        out.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

/// Static icon reference for a pinned item (None for separators or items
/// whose icon is still being extracted). `recycle_bin_empty` selects the
/// Recycle Bin module's empty/full icon.
pub fn pinned_icon_ref(item: &DockItem, recycle_bin_empty: bool) -> Option<IconRef> {
    match item {
        DockItem::Settings(s) => {
            let name = assets::resource_file_name(&s.path);
            Some(IconRef {
                id: format!("asset:{name}"),
                source: IconSource::Asset(name),
            })
        }
        DockItem::WindowsModule(m) => windows_module_icon_ref(m, recycle_bin_empty),
        DockItem::Program(p) => {
            let cached = crate::win32::icons::cached_program_icon_path(&p.path);
            if cached.is_file() {
                Some(IconRef {
                    id: format!("program:{}", p.path),
                    source: IconSource::File(cached),
                })
            } else {
                None
            }
        }
        DockItem::Folder(f) => {
            let cached = crate::win32::icons::cached_folder_icon_path(&f.path);
            if cached.is_file() {
                Some(IconRef {
                    id: format!("folder:{}", f.path),
                    source: IconSource::File(cached),
                })
            } else {
                Some(IconRef {
                    id: "asset:folder.png".to_string(),
                    source: IconSource::Asset("folder.png".to_string()),
                })
            }
        }
        DockItem::Separator(_) => None,
    }
}

fn windows_module_icon_ref(m: &WindowsModuleItem, recycle_bin_empty: bool) -> Option<IconRef> {
    let file = match m.module.as_str() {
        "start" => "start_menu.png",
        "mypc" => "my_computer.png",
        "trash" => {
            if recycle_bin_empty {
                "trash_empty.png"
            } else {
                "trash.png"
            }
        }
        "ctrlpnl" => "control.png",
        "pconfig" => "windows_settings.png",
        _ => return None,
    };
    Some(IconRef {
        id: format!("asset:{file}"),
        source: IconSource::Asset(file.to_string()),
    })
}

/// Icon reference for a running-but-unpinned app: System Settings uses the
/// bundled asset, other apps use the extracted icon cache.
pub fn running_icon_ref(exe_path: &str) -> Option<IconRef> {
    let file_name = std::path::Path::new(exe_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if file_name.eq_ignore_ascii_case("SystemSettings.exe") {
        return Some(IconRef {
            id: "asset:windows_settings.png".to_string(),
            source: IconSource::Asset("windows_settings.png".to_string()),
        });
    }
    let cached = crate::win32::icons::cached_program_icon_path(exe_path);
    if cached.is_file() {
        Some(IconRef {
            id: format!("program:{exe_path}"),
            source: IconSource::File(cached),
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycle_bin_module_icon_switches_with_empty_state() {
        let module = WindowsModuleItem::new("Recycle Bin", "trash");
        let full = windows_module_icon_ref(&module, false).unwrap();
        assert_eq!(full.id, "asset:trash.png");
        assert!(matches!(full.source, IconSource::Asset(ref name) if name == "trash.png"));

        let empty = windows_module_icon_ref(&module, true).unwrap();
        assert_eq!(empty.id, "asset:trash_empty.png");
        assert!(matches!(empty.source, IconSource::Asset(ref name) if name == "trash_empty.png"));
    }
}
