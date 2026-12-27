//! Window preview popup: one live DWM thumbnail per open window of the
//! hovered program, with titles, fade in/out and a taskbar-style close button
//! overlaid on each thumbnail's top-right corner.
//!
//! DWM thumbnails composite above normal window content and ignore window
//! regions, so each thumbnail lives in its own native click-through top-level
//! window (rounded via DWM corner preference) and each close button in its own
//! small circular layered window. The popup window itself only draws the rows
//! and titles.

use super::layout::RectD;
use super::messages::*;
use super::glyphs;
use crate::model::HorizontalAnchor;
use crate::render::pixmap::*;
use crate::render::text::{FontWeight, TextEngine};
use crate::theme::ThemeColor;
use crate::win32::layered::{create_popup_window, register_window_class, LayeredCanvas};
use crate::win32::util::{cursor_pos, make_lparam_xy};
use crate::window_title::format_title;
use tiny_skia::Pixmap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::core::BOOL;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::Graphics::Dwm::{DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE};
use windows::Win32::Graphics::Gdi::{CreateEllipticRgn, SetWindowRgn};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadCursorW, PostMessageW, SetCursor, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWLP_USERDATA, HTTRANSPARENT, HWND_TOPMOST, IDC_HAND, LWA_ALPHA, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_ERASEBKGND,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WM_SETCURSOR, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

pub const PREVIEW_CLASS: &str = "CedroDockPreviewWindow";
pub const THUMB_CLASS: &str = "CedroDockThumbWindow";
pub const CLOSE_BTN_CLASS: &str = "CedroDockCloseButtonWindow";

const THUMB_W: f64 = 144.0;
const THUMB_H: f64 = 81.0;
const MAX_ROUNDING: i32 = 8;
const TITLE_MAX_W: f64 = 123.0;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const ROW_PAD_X: f64 = 6.0;
const ROW_PAD_TOP: f64 = 6.0;
const ROW_SPACING: f64 = 6.0;
const PANEL_MARGIN: f64 = 4.0;
const CLOSE_SIZE: i32 = 22;
const CLOSE_ALPHA_MAX: f64 = 200.0;
const DWMWA_WINDOW_CORNER_PREFERENCE: i32 = 33;

/// Screen geometry captured from the hovered dock item (physical pixels and
/// DIPs) used to place the preview popup outside the visible dock bar.
#[derive(Clone, Debug)]
pub struct AnchorInfo {
    pub anchor_rect_px: (f32, f32, f32, f32),
    pub bar_rect_px: (f32, f32, f32, f32),
    /// Hovered button rectangle relative to the visible bar, DIPs.
    pub anchor_local: RectD,
    pub bar_w_dip: f64,
    pub bar_h_dip: f64,
    pub zoom: f64,
    pub vertical_dock: bool,
    pub horizontal_anchor: HorizontalAnchor,
}

pub struct PreviewRow {
    pub source_handle: isize,
    pub thumb_hwnd: HWND,
    pub close_hwnd: HWND,
    close_canvas: Option<LayeredCanvas>,
    pub close_id: usize,
    pub area_rect_px: (i32, i32, i32, i32),
    pub row_rect_px: (i32, i32, i32, i32),
    pub close_rect_px: (i32, i32, i32, i32),
    pub close_alpha: f64,
    pub close_target: f64,
    close_shown: bool,
}

unsafe extern "system" fn preview_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEMOVE => {
                let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
                if dock != 0 {
                    let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_PREVIEW_MOUSE, WPARAM(1), LPARAM(0));
                }
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE_MSG => {
                let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
                if dock != 0 {
                    let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_PREVIEW_MOUSE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if let Some((x, y)) = cursor_pos() {
                    let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
                    if dock != 0 {
                        let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_PREVIEW_CLICK, WPARAM(0), make_lparam_xy(x, y));
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn thumb_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCHITTEST {
            return LRESULT(HTTRANSPARENT as isize);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn close_ids() -> &'static std::sync::Mutex<std::collections::HashMap<isize, usize>> {
    static IDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<isize, usize>>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

unsafe extern "system" fn close_btn_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
        let id = close_ids().lock().ok().and_then(|m| m.get(&(hwnd.0 as isize)).copied()).unwrap_or(0);
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                SetCursor(Some(LoadCursorW(None, IDC_HAND).unwrap_or_default()));
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                SetCursor(Some(LoadCursorW(None, IDC_HAND).unwrap_or_default()));
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE_MSG => {
                if dock != 0 {
                    let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_CLOSE_BTN, WPARAM(id), LPARAM(1));
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if dock != 0 {
                    let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_CLOSE_BTN, WPARAM(id), LPARAM(2));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

impl Drop for PreviewPopup {
    fn drop(&mut self) {
        self.clear_rows();
        if !self.hwnd.0.is_null() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

pub struct PreviewPopup {
    pub hwnd: HWND,
    dock_hwnd: isize,
    canvas: LayeredCanvas,
    pub visible: bool,
    pub fade: f64,
    pub fade_target: f64,
    pub hide_after_fade: bool,
    pub rows: Vec<PreviewRow>,
    pub source_handles: Vec<isize>,
    pub app_label: String,
    pub exe_path: String,
    pub popup_x: i32,
    pub popup_y: i32,
    pub popup_w: i32,
    pub popup_h: i32,
    pub scale: f64,
    pub hovered_row: i32,
}

impl PreviewPopup {
    pub fn new(dock_hwnd: isize) -> Option<PreviewPopup> {
        register_window_class(PREVIEW_CLASS, Some(preview_wndproc));
        register_window_class(THUMB_CLASS, Some(thumb_wndproc));
        register_window_class(CLOSE_BTN_CLASS, Some(close_btn_wndproc));
        let hwnd = create_popup_window(
            PREVIEW_CLASS,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
            WS_POPUP,
        )?;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, dock_hwnd);
        }
        Some(PreviewPopup {
            hwnd,
            dock_hwnd,
            canvas: LayeredCanvas::new(1, 1)?,
            visible: false,
            fade: 1.0,
            fade_target: 1.0,
            hide_after_fade: false,
            rows: Vec::new(),
            source_handles: Vec::new(),
            app_label: String::new(),
            exe_path: String::new(),
            popup_x: 0,
            popup_y: 0,
            popup_w: 0,
            popup_h: 0,
            scale: 1.0,
            hovered_row: -1,
        })
    }

    pub fn set_dock_hwnd(&mut self, dock_hwnd: isize) {
        self.dock_hwnd = dock_hwnd;
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, dock_hwnd);
        }
    }

    pub fn clear_rows(&mut self) {
        for row in self.rows.drain(..) {
            if !row.thumb_hwnd.0.is_null() {
                let _ = unsafe { DestroyWindow(row.thumb_hwnd) };
            }
            if !row.close_hwnd.0.is_null() {
                let _ = unsafe { DestroyWindow(row.close_hwnd) };
            }
        }
        self.source_handles.clear();
        self.hovered_row = -1;
    }

    pub fn matches_source(&self, handles: &[isize]) -> bool {
        self.visible && handles == self.source_handles.as_slice()
    }

    /// Populates rows, positions the popup next to the anchor and shows it
    /// (fading in when it was hidden).
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        windows: &[(isize, String)],
        app_label: &str,
        exe_path: &str,
        scale: f64,
        color_rgb: &str,
        rounding: i32,
        row_opacity: f64,
        anchor: &AnchorInfo,
        text: &mut TextEngine,
    ) {
        let was_visible = self.visible;
        self.clear_rows();
        self.scale = scale;
        self.app_label = app_label.to_string();
        self.exe_path = exe_path.to_string();
        let s = scale as f32;
        let rgb = crate::render::assets::parse_rgb(color_rgb);
        let base = ThemeColor::new((row_opacity.clamp(0.0, 1.0) * 255.0).round() as u8, rgb[0], rgb[1], rgb[2]);
        let dark_bg = crate::window_title::is_dark_background(Some(color_rgb));
        let text_color = if dark_bg { ThemeColor::from_rgb(0xCC, 0xCC, 0xCC) } else { ThemeColor::from_rgb(0x44, 0x44, 0x44) };
        let radius = rounding.min(MAX_ROUNDING).max(0) as f32 * s;

        // Layout rows (DIPs -> px) and build title layouts.
        struct PendingRow {
            handle: isize,
            title: Option<crate::render::text::TextLayout>,
            row_y_dip: f64,
            row_h_dip: f64,
        }
        let mut pending = Vec::with_capacity(windows.len());
        let mut y_dip = PANEL_MARGIN;
        for (i, (handle, title)) in windows.iter().enumerate() {
            if i > 0 {
                y_dip += ROW_SPACING;
            }
            let formatted = format_title(Some(title.as_str()), Some(app_label));
            let layout = text.layout(&formatted, "Segoe UI", 12.0 * s, FontWeight::Regular, Some((TITLE_MAX_W as f32) * s), true);
            let title_h_dip = layout.as_ref().map(|l| l.height() as f64 / scale).unwrap_or(16.0);
            let row_h_dip = ROW_PAD_TOP + THUMB_H + 4.0 + title_h_dip + 4.0;
            pending.push(PendingRow {
                handle: *handle,
                title: layout,
                row_y_dip: y_dip,
                row_h_dip,
            });
            y_dip += row_h_dip;
        }
        let panel_w_dip = PANEL_MARGIN * 2.0 + 2.0 * ROW_PAD_X + THUMB_W;
        let panel_h_dip = y_dip + PANEL_MARGIN;
        let w_px = (panel_w_dip * scale).ceil() as i32;
        let h_px = (panel_h_dip * scale).ceil() as i32;
        if !self.canvas.ensure_size(w_px, h_px) {
            return;
        }
        let Some(mut pix) = Pixmap::new(w_px as u32, h_px as u32) else {
            return;
        };

        let row_w_px = ((2.0 * ROW_PAD_X + THUMB_W) * scale) as f32;
        let row_x_px = PANEL_MARGIN as f32 * s;
        for (i, p) in pending.iter().enumerate() {
            let row_y_px = p.row_y_dip as f32 * s;
            let row_h_px = p.row_h_dip as f32 * s;
            fill_round_rect(&mut pix, row_x_px, row_y_px, row_w_px, row_h_px, radius, base);
            let _ = i;
        }
        // Draw titles.
        for p in &pending {
            if let Some(layout) = &p.title {
                let tw = layout.width();
                let content_x = row_x_px + ROW_PAD_X as f32 * s;
                let content_w = THUMB_W as f32 * s;
                let x = content_x + (content_w - tw) / 2.0;
                let y = (p.row_y_dip as f32 + (ROW_PAD_TOP + THUMB_H + 4.0) as f32) * s;
                let _ = text.draw(&mut pix, x, y, layout, text_color);
            }
        }
        self.canvas.copy_from_pixmap(&pix);

        // Compute popup position from the anchor geometry.
        let (popup_x, popup_y) = compute_popup_position(w_px, h_px, anchor, scale);

        // Present, show, and register thumbnails at the row areas.
        self.popup_x = popup_x;
        self.popup_y = popup_y;
        self.popup_w = w_px;
        self.popup_h = h_px;
        if !was_visible {
            self.fade = 0.0;
            self.fade_target = 1.0;
            self.hide_after_fade = false;
        }
        let alpha = (self.fade.clamp(0.0, 1.0) * 255.0).round() as u8;
        super::debug_dump_canvas(&self.canvas, "preview");
        self.canvas.present_alpha(self.hwnd, popup_x, popup_y, alpha);
        if !was_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }

        for p in pending {
            // Thumbnail area in physical screen pixels.
            let ax = popup_x + ((PANEL_MARGIN + ROW_PAD_X) * scale).round() as i32;
            let ay = popup_y + (p.row_y_dip * scale).round() as i32 + (ROW_PAD_TOP * scale).round() as i32;
            let aw = (THUMB_W * scale).round() as i32;
            let ah = (THUMB_H * scale).round() as i32;
            let row_rect = (
                popup_x + (row_x_px.round() as i32),
                popup_y + (p.row_y_dip as f32 * s).round() as i32,
                row_w_px.round() as i32,
                (p.row_h_dip as f32 * s).round() as i32,
            );
            let (thumb_hwnd, close_hwnd, close_id, close_canvas) = match create_thumb_window(p.handle, ax, ay, aw, ah, rounding, alpha, self.dock_hwnd) {
                Some(v) => v,
                None => (HWND::default(), HWND::default(), 0, None),
            };
            let close_rect = (ax + aw - CLOSE_SIZE - 2, ay + 2, CLOSE_SIZE, CLOSE_SIZE);
            self.rows.push(PreviewRow {
                source_handle: p.handle,
                thumb_hwnd,
                close_hwnd,
                close_canvas,
                close_id,
                area_rect_px: (ax, ay, aw, ah),
                row_rect_px: row_rect,
                close_rect_px: close_rect,
                close_alpha: 0.0,
                close_target: 0.0,
                close_shown: false,
            });
            self.source_handles.push(p.handle);
        }
    }

    pub fn is_point_over(&self, x: i32, y: i32) -> bool {
        if !self.visible {
            return false;
        }
        if x >= self.popup_x && x < self.popup_x + self.popup_w && y >= self.popup_y && y < self.popup_y + self.popup_h {
            return true;
        }
        for row in &self.rows {
            let (cx, cy, cw, ch) = row.close_rect_px;
            if x >= cx && x < cx + cw && y >= cy && y < cy + ch {
                return true;
            }
        }
        false
    }

    pub fn is_point_over_row(&self, row: &PreviewRow, x: i32, y: i32) -> bool {
        let (rx, ry, rw, rh) = row.row_rect_px;
        let (cx, cy, cw, ch) = row.close_rect_px;
        (x >= rx && x < rx + rw && y >= ry && y < ry + rh) || (x >= cx && x < cx + cw && y >= cy && y < cy + ch)
    }

    pub fn row_at_point(&self, x: i32, y: i32) -> Option<usize> {
        self.rows.iter().position(|r| {
            let (ax, ay, aw, ah) = r.area_rect_px;
            x >= ax && x < ax + aw && y >= ay && y < ay + ah
        })
    }

    pub fn hide_popup(&mut self) {
        if !self.visible {
            return;
        }
        self.fade_target = 0.0;
        self.hide_after_fade = true;
    }

    pub fn cancel_hide(&mut self) {
        if self.fade_target < 1.0 {
            self.fade_target = 1.0;
            self.hide_after_fade = false;
        }
    }

    pub fn hide_now(&mut self) {
        self.clear_rows();
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.fade = 1.0;
        self.fade_target = 1.0;
        self.hide_after_fade = false;
    }

    /// Advances popup and close-button fades by `dt_ms`; returns true while
    /// any fade animation still needs ticks.
    pub fn tick_fade(&mut self, dt_ms: f64) -> bool {
        let mut busy = false;
        if self.visible {
            if (self.fade - self.fade_target).abs() > 1e-4 {
                busy = true;
                let step = (dt_ms / PREVIEW_FADE_MS).clamp(0.0, 1.0);
                if self.fade < self.fade_target {
                    self.fade = (self.fade + step).min(self.fade_target);
                } else {
                    self.fade = (self.fade - step).max(self.fade_target);
                }
                let alpha = (self.fade.clamp(0.0, 1.0) * 255.0).round() as u8;
                self.canvas.present_alpha(self.hwnd, self.popup_x, self.popup_y, alpha);
                for row in &self.rows {
                    set_thumb_opacity(row.thumb_hwnd, alpha);
                }
                if (self.fade - self.fade_target).abs() <= 1e-4 {
                    if self.fade_target <= 0.0 && self.hide_after_fade {
                        self.finish_hide();
                    }
                }
            }
        }
        // Close buttons fade independently.
        let close_step = CLOSE_ALPHA_MAX * (dt_ms / PREVIEW_FADE_MS).clamp(0.0, 1.0);
        for row in self.rows.iter_mut() {
            if (row.close_alpha - row.close_target).abs() > 0.5 {
                busy = true;
                if row.close_alpha < row.close_target {
                    row.close_alpha = (row.close_alpha + close_step).min(row.close_target);
                } else {
                    row.close_alpha = (row.close_alpha - close_step).max(row.close_target);
                }
                if row.close_target > 0.0 && !row.close_shown {
                    unsafe {
                        let _ = ShowWindow(row.close_hwnd, SW_SHOWNOACTIVATE);
                    }
                    row.close_shown = true;
                }
                let (cx, cy, _, _) = row.close_rect_px;
                let alpha_now = row.close_alpha.round().clamp(0.0, 255.0) as u8;
                if let Some(canvas) = row.close_canvas.as_ref() {
                    let ok = canvas.present_alpha(row.close_hwnd, cx, cy, alpha_now);
                    super::debug_log(&format!("close fade alpha={alpha_now} target={} present={ok} canvas={}x{}", row.close_target, canvas.width, canvas.height));
                } else {
                    super::debug_log("close fade: no canvas");
                }
                if row.close_alpha <= 0.0 && row.close_shown && row.close_target <= 0.0 {
                    unsafe {
                        let _ = ShowWindow(row.close_hwnd, SW_HIDE);
                    }
                    row.close_shown = false;
                }
            }
        }
        busy
    }

    fn finish_hide(&mut self) {
        self.clear_rows();
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.fade = 1.0;
        self.fade_target = 1.0;
        self.hide_after_fade = false;
    }

    /// Sets the close-button fade target for each row (active row shows its
    /// close button; others hide).
    pub fn set_close_targets(&mut self, active: Option<usize>) {
        for (i, row) in self.rows.iter_mut().enumerate() {
            row.close_target = if Some(i) == active { CLOSE_ALPHA_MAX } else { 0.0 };
        }
    }
}

fn compute_popup_position(w: i32, h: i32, anchor: &AnchorInfo, scale: f64) -> (i32, i32) {
    let (ax, ay, aw, ah) = anchor.anchor_rect_px;
    let (bx, by, bw, bh) = anchor.bar_rect_px;
    let center = ((ax + aw / 2.0) as i32, (ay + ah / 2.0) as i32);
    let work = crate::win32::util::work_area_for_point(center.0, center.1);
    let rect = anchor.anchor_local;
    let zoom = anchor.zoom;
    let grow_x = rect.w * (zoom - 1.0) / 2.0;
    let grow_y = rect.h * (zoom - 1.0) / 2.0;
    let clear_above = (grow_y - rect.y).max(0.0);
    let clear_below = (rect.bottom() + grow_y - anchor.bar_h_dip).max(0.0);
    let clear_left = (grow_x - rect.x).max(0.0);
    let clear_right = (rect.right() + grow_x - anchor.bar_w_dip).max(0.0);

    let anchor_cx = ax + aw / 2.0;
    let anchor_cy = ay + ah / 2.0;
    let mut popup_x = (anchor_cx - w as f32 / 2.0).round() as i32;
    let mut popup_y = (by + bh + (clear_below as f32 * scale as f32).round() + 4.0) as i32;
    if let Some(work) = work {
        let (wl, wt, wr, wb) = (work.min_x as i32, work.min_y as i32, work.max_x() as i32, work.max_y() as i32);
        if anchor.vertical_dock {
            let popup_right_x = (bx + bw) as i32 + (clear_right as f32 * scale as f32).round() as i32 + 4;
            let popup_left_x = bx as i32 - (clear_left as f32 * scale as f32).round() as i32 - w - 4;
            let place_right = anchor.horizontal_anchor != HorizontalAnchor::Right;
            let mut px = if place_right { popup_right_x } else { popup_left_x };
            let py = (anchor_cy - h as f32 / 2.0).round() as i32;
            if place_right && px + w > wr {
                px = popup_left_x;
            } else if !place_right && px < wl {
                px = popup_right_x;
            }
            popup_x = px.clamp(wl + 4, (wr - w - 4).max(wl + 4));
            popup_y = py.clamp(wt + 4, (wb - h - 4).max(wt + 4));
        } else {
            if popup_y + h > wb {
                popup_y = by as i32 - (clear_above as f32 * scale as f32).round() as i32 - h - 4;
            }
            popup_x = popup_x.clamp(wl + 4, (wr - w - 4).max(wl + 4));
            popup_y = popup_y.max(wt + 4);
        }
    }
    (popup_x, popup_y)
}

/// Creates a click-through thumbnail window for `source` and its close button.
/// Returns (thumb hwnd, close hwnd, close id).
#[allow(clippy::too_many_arguments)]
fn create_thumb_window(source: isize, x: i32, y: i32, w: i32, h: i32, rounding: i32, alpha: u8, dock_hwnd: isize) -> Option<(HWND, HWND, usize, Option<LayeredCanvas>)> {
    if source == 0 || w <= 0 || h <= 0 {
        return None;
    }
    let dest = create_popup_window(THUMB_CLASS, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP | WS_VISIBLE)?;
    let corner: i32 = if rounding <= 2 {
        1 // DWMWCP_DONOTROUND
    } else if rounding <= 5 {
        3 // DWMWCP_ROUNDSMALL
    } else {
        2 // DWMWCP_ROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(dest, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(DWMWA_WINDOW_CORNER_PREFERENCE), &corner as *const i32 as *const core::ffi::c_void, 4);
    }
    let source_hwnd = HWND(source as *mut core::ffi::c_void);
    let thumb = match unsafe { DwmRegisterThumbnail(dest, source_hwnd) } {
        Ok(t) => t,
        Err(_) => {
            unsafe {
                let _ = DestroyWindow(dest);
            }
            return None;
        }
    };
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
        rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
        rcSource: RECT::default(),
        opacity: 255,
        fVisible: BOOL(1),
        fSourceClientAreaOnly: BOOL(0),
    };
    unsafe {
        let _ = DwmUpdateThumbnailProperties(thumb, &props);
        let _ = SetWindowPos(dest, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    set_thumb_opacity(dest, alpha);

    // Close button window overlaid on the thumbnail's top-right corner.
    let close = create_close_button_window(x + w - CLOSE_SIZE - 2, y + 2, alpha, dock_hwnd);
    Some((dest, close.0, close.1, close.2))
}

static NEXT_CLOSE_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn create_close_button_window(x: i32, y: i32, _alpha: u8, dock_hwnd: isize) -> (HWND, usize, Option<LayeredCanvas>) {
    let id = NEXT_CLOSE_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let Some(hwnd) = create_popup_window(
        CLOSE_BTN_CLASS,
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
        WS_POPUP,
    ) else {
        return (HWND::default(), id, None);
    };
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, dock_hwnd);
        if let Ok(mut map) = close_ids().lock() {
            map.insert(hwnd.0 as isize, id);
        }
        // Per-pixel alpha (UpdateLayeredWindow) already clips the round button;
        // a window region is unnecessary and would make UpdateLayeredWindow fail.
        let _ = (CreateEllipticRgn, SetWindowRgn, SetLayeredWindowAttributes, LWA_ALPHA, COLORREF(0));
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, CLOSE_SIZE, CLOSE_SIZE, SWP_NOACTIVATE);
    }
    // Paint the dark circle + white X once.
    if let Some(mut canvas) = LayeredCanvas::new(CLOSE_SIZE, CLOSE_SIZE)
        && let Some(mut pix) = Pixmap::new(CLOSE_SIZE as u32, CLOSE_SIZE as u32)
    {
        let size = CLOSE_SIZE as f32;
        // Dark circle: ellipse (1,1) size 20 (Size-3), color alpha 220.
        fill_circle(&mut pix, 1.0 + (size - 3.0) / 2.0, 1.0 + (size - 3.0) / 2.0, (size - 3.0) / 2.0, ThemeColor::new(220, 0, 0, 0));
        // White X: pen 1.7, round caps, centered on the circle's own center.
        let c = (size - 1.0) / 2.0;
        let half = (size - 7.0) / 4.0;
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(c - half, c - half);
        pb.line_to(c + half, c + half);
        pb.move_to(c + half, c - half);
        pb.line_to(c - half, c + half);
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(crate::render::pixmap::sk_color(ThemeColor::white()));
            paint.anti_alias = true;
            let stroke = tiny_skia::Stroke {
                width: 1.7,
                line_cap: tiny_skia::LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..Default::default()
            };
            pix.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
        }
        canvas.copy_from_pixmap(&pix);
        canvas.present_alpha(hwnd, x, y, 0);
        return (hwnd, id, Some(canvas));
    }
    (hwnd, id, None)
}

/// Cross-module closing of a thumbnail: unregisters nothing extra (destroying
/// the destination window unregisters its thumbnails automatically).
pub fn set_thumb_opacity(hwnd: HWND, alpha: u8) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 == 0 {
            SetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
    }
}

#[allow(dead_code)]
fn _unused() {
    let _ = PCWSTR(std::ptr::null());
    let _ = POINT::default();
    let _ = DwmUnregisterThumbnail;
    let _ = glyphs::CHECK;
    let _ = WS_EX_TRANSPARENT;
    let _ = SWP_NOSIZE;
    let _ = SWP_NOZORDER;
    let _ = SWP_SHOWWINDOW;
}


