//! Dock screen positioning (static anchors or dynamic saved position).

use crate::model::{DockModel, HorizontalAnchor, PositioningMode, VerticalAnchor};

/// Immutable rectangle describing screen bounds in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenBounds {
    pub fn max_x(self) -> f64 {
        self.min_x + self.width
    }
    pub fn max_y(self) -> f64 {
        self.min_y + self.height
    }
}

/// Snaps to a whole pixel; `f64::round` rounds halves away from zero, like
/// the original `Math.Round(value, MidpointRounding.AwayFromZero)`.
pub fn snap_to_pixel(value: f64) -> f64 {
    value.round()
}

pub fn resolve_horizontal(bounds: ScreenBounds, width: f64, anchor: HorizontalAnchor, left_spacing: i32, right_spacing: i32) -> f64 {
    match anchor {
        HorizontalAnchor::Left => bounds.min_x + left_spacing as f64,
        HorizontalAnchor::Middle => bounds.min_x + (bounds.width - width) / 2.0,
        HorizontalAnchor::Right => bounds.max_x() - width - right_spacing as f64,
    }
}

pub fn resolve_vertical(bounds: ScreenBounds, height: f64, anchor: VerticalAnchor, top_spacing: i32, bottom_spacing: i32) -> f64 {
    match anchor {
        VerticalAnchor::Top => bounds.min_y + top_spacing as f64,
        VerticalAnchor::Middle => bounds.min_y + (bounds.height - height) / 2.0,
        VerticalAnchor::Down => bounds.max_y() - height - bottom_spacing as f64,
    }
}

/// Computes the visible dock bar's screen position in device pixels.
/// In dynamic mode the persisted bar position is returned; in static mode the
/// bar is anchored inside the primary screen's working area.
pub fn resolve_position(model: &DockModel, work_area: Option<ScreenBounds>, bar_width: f64, bar_height: f64) -> (f64, f64) {
    if model.positioning_mode == PositioningMode::Dynamic {
        return (snap_to_pixel(model.dock_position_x), snap_to_pixel(model.dock_position_y));
    }
    let Some(bounds) = work_area else {
        return (0.0, 0.0);
    };
    let x = snap_to_pixel(resolve_horizontal(bounds, bar_width, model.horizontal_anchor, model.left_spacing, model.right_spacing));
    let y = snap_to_pixel(resolve_vertical(bounds, bar_height, model.vertical_anchor, model.top_spacing, model.bottom_spacing));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> ScreenBounds {
        ScreenBounds { min_x: 0.0, min_y: 0.0, width: 1920.0, height: 1040.0 }
    }

    #[test]
    fn static_anchors() {
        let mut m = DockModel::default();
        // default: horizontal middle, vertical top, top spacing 20
        let (x, y) = resolve_position(&m, Some(bounds()), 400.0, 80.0);
        assert_eq!((x, y), (760.0, 20.0));
        m.horizontal_anchor = HorizontalAnchor::Left;
        m.vertical_anchor = VerticalAnchor::Down;
        m.left_spacing = 10;
        m.bottom_spacing = 30;
        let (x, y) = resolve_position(&m, Some(bounds()), 400.0, 80.0);
        assert_eq!((x, y), (10.0, 930.0));
        m.horizontal_anchor = HorizontalAnchor::Right;
        m.vertical_anchor = VerticalAnchor::Middle;
        m.right_spacing = 15;
        let (x, y) = resolve_position(&m, Some(bounds()), 401.0, 81.0);
        assert_eq!(x, 1920.0 - 401.0 - 15.0);
        assert_eq!(y, ((1040.0f64 - 81.0) / 2.0).round());
    }

    #[test]
    fn dynamic_uses_saved_position_snapped() {
        let mut m = DockModel::default();
        m.positioning_mode = PositioningMode::Dynamic;
        m.set_dock_position(718.5, 28.2);
        assert_eq!(resolve_position(&m, Some(bounds()), 400.0, 80.0), (719.0, 28.0));
        m.set_dock_position(-100.5, -0.5);
        assert_eq!(resolve_position(&m, None, 1.0, 1.0), (-101.0, -1.0));
    }

    #[test]
    fn static_without_screen_bounds_is_origin() {
        let m = DockModel::default();
        assert_eq!(resolve_position(&m, None, 100.0, 50.0), (0.0, 0.0));
    }

    #[test]
    fn static_anchors_inside_secondary_monitor_bounds() {
        let mut m = DockModel::default();
        m.horizontal_anchor = HorizontalAnchor::Left;
        m.vertical_anchor = VerticalAnchor::Top;
        m.left_spacing = 10;
        m.top_spacing = 20;
        let secondary = ScreenBounds { min_x: -1920.0, min_y: 0.0, width: 1920.0, height: 1040.0 };
        assert_eq!(resolve_position(&m, Some(secondary), 400.0, 80.0), (-1910.0, 20.0));
        m.horizontal_anchor = HorizontalAnchor::Right;
        m.vertical_anchor = VerticalAnchor::Down;
        m.right_spacing = 10;
        m.bottom_spacing = 20;
        assert_eq!(resolve_position(&m, Some(secondary), 400.0, 80.0), (-410.0, 940.0));
    }
}
