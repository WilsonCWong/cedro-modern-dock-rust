//! Themed tooltip popup shown when hovering a dock item.

use crate::positioning::ScreenBounds;
use crate::render::pixmap::{fill_round_rect, stroke_round_rect_inside};
use crate::render::text::{FontWeight, TextEngine};
use crate::theme_render::{TooltipColors, TooltipPlacement};
use crate::win32::layered::{create_popup_window, register_window_class, LayeredCanvas};
use crate::win32::util::hwnd_raw;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    SW_HIDE, SW_SHOWNOACTIVATE,
};
use tiny_skia::Pixmap;

const CLASS_NAME: &str = "CedroDockTooltipWindow";

unsafe extern "system" fn tooltip_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub struct TooltipWindow {
    hwnd: HWND,
    canvas: LayeredCanvas,
    pub visible: bool,
}

impl Drop for TooltipWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

impl TooltipWindow {
    pub fn new() -> Option<Self> {
        register_window_class(CLASS_NAME, Some(tooltip_wndproc));
        let hwnd = create_popup_window(
            CLASS_NAME,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            WS_POPUP,
        )?;
        Some(TooltipWindow {
            hwnd,
            canvas: LayeredCanvas::new(1, 1)?,
            visible: false,
        })
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    /// Shows a tooltip for `text` anchored to the hovered button's physical
    /// screen rect `anchor` (x, y, w, h). Returns true when shown.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        text: &str,
        scale: f64,
        colors: &TooltipColors,
        anchor: (f32, f32, f32, f32),
        placement: TooltipPlacement,
        gap_px: f32,
        work: Option<ScreenBounds>,
        text_engine: &mut TextEngine,
    ) -> bool {
        let s = scale as f32;
        let font_px = 12.0 * s;
        let Some(layout) = text_engine.layout(text, "Segoe UI", font_px, FontWeight::Medium, None, false) else {
            return false;
        };
        let pad_x = 10.0 * s;
        let pad_y = 5.0 * s;
        let border = 1.0 * s;
        let w_px = (layout.width() + pad_x * 2.0).ceil() as i32;
        let h_px = (layout.height() + pad_y * 2.0).ceil() as i32;
        if w_px <= 0 || h_px <= 0 {
            return false;
        }
        if !self.canvas.ensure_size(w_px, h_px) {
            return false;
        }
        let Some(mut pix) = Pixmap::new(w_px as u32, h_px as u32) else {
            return false;
        };
        let radius = colors.radius as f32 * s;
        fill_round_rect(&mut pix, 0.0, 0.0, w_px as f32, h_px as f32, radius, colors.background);
        stroke_round_rect_inside(&mut pix, 0.0, 0.0, w_px as f32, h_px as f32, radius, colors.border, border);
        let _ = text_engine.draw(&mut pix, pad_x, pad_y, &layout, colors.foreground);
        self.canvas.copy_from_pixmap(&pix);

        // Placement: left-aligned with the anchor for top/bottom, top-aligned
        // for left/right, like the original tooltip offsets.
        let (ax, ay, aw, ah) = anchor;
        let (mut x, mut y) = match placement {
            TooltipPlacement::Bottom => (ax, ay + ah + gap_px),
            TooltipPlacement::Top => (ax, ay - gap_px - h_px as f32),
            TooltipPlacement::Right => (ax + aw + gap_px, ay),
            TooltipPlacement::Left => (ax - gap_px - w_px as f32, ay),
        };
        if let Some(work) = work {
            let (wx, wy, wr, wb) = (work.min_x as f32, work.min_y as f32, work.max_x() as f32, work.max_y() as f32);
            x = x.clamp(wx + 4.0, (wr - w_px as f32 - 4.0).max(wx + 4.0));
            y = y.clamp(wy + 4.0, (wb - h_px as f32 - 4.0).max(wy + 4.0));
        }
        super::debug_dump_canvas(&self.canvas, "tooltip");
        self.canvas.present(self.hwnd, x.round() as i32, y.round() as i32);
        if !self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }
        true
    }

    pub fn handle(&self) -> isize {
        hwnd_raw(self.hwnd)
    }
}
