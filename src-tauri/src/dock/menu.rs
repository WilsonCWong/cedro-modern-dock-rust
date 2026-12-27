//! Custom themed context menus for the dock: rounded opaque frames with soft
//! shadows, icon glyphs, headers, danger items, radio checks and submenus.
//! Menus are no-activate popup windows rendered with tiny-skia + DirectWrite;
//! outside clicks are detected by a menu-scoped low-level mouse hook.

use super::glyphs;
use super::icon_cache::IconCache;
use super::layout::Slot;
use super::messages::*;
use super::render::IconRef;
use crate::render::pixmap::*;
use crate::render::text::{FontWeight, TextEngine, TextLayout};
use crate::theme::ThemeColor;
use crate::theme_render::{MenuColors, ShadowSpec};
use crate::win32::layered::{create_popup_window, register_window_class, LayeredCanvas};
use crate::win32::util::{cursor_pos, lparam_xy, make_lparam_xy};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, PostMessageW, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, MA_NOACTIVATE, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

pub const MENU_CLASS: &str = "CedroDockMenuWindow";

// Layout constants (DIPs), mirroring CedroStyles.axaml.
const MARGIN_L: f32 = 8.0;
const MARGIN_T: f32 = 6.0;
const MARGIN_R: f32 = 8.0;
const MARGIN_B: f32 = 12.0;
const FRAME_PADDING: f32 = 5.0;
const MIN_WIDTH: f32 = 250.0;
const ITEM_HEIGHT: f32 = 32.0;
const ITEM_PAD_X: f32 = 10.0;
const ICON_BOX: f32 = 16.0;
const ICON_GAP: f32 = 10.0;
const FONT_SIZE: f32 = 13.0;
const SUB_FONT_SIZE: f32 = 11.0;
const HEADER_ICON: f32 = 28.0;
const HEADER_GAP: f32 = 10.0;
const HEADER_MAX_TEXT: f32 = 220.0;

#[derive(Clone, Debug)]
pub enum MenuAction {
    LaunchPinned(usize),
    LaunchRunning(usize),
    RenamePinned(usize),
    RetargetPinned(usize),
    OpenLocationPinned(usize),
    AddSeparatorAfterPinned(usize),
    CloseAllPinned(usize),
    RemovePinned(usize),
    RemoveSeparatorPinned(usize),
    EmptyRecycleBin,
    PinRunning(usize),
    CloseAllRunning(usize),
    AddProgram,
    AddFolder,
    AddSeparatorAt(usize),
    SetTheme(String),
    ManageThemes,
    ToggleLock,
    OpenSettings,
    Exit,
}

#[derive(Clone)]
pub enum MenuEntry {
    Item {
        label: String,
        glyph: Option<&'static str>,
        action: Option<MenuAction>,
        danger: bool,
        checked: bool,
        icon: Option<IconRef>,
        submenu: Option<Vec<MenuEntry>>,
    },
    Header {
        title: String,
        subtitle: Option<String>,
        icon: Option<IconRef>,
    },
    Separator,
}

impl MenuEntry {
    pub fn item(label: impl Into<String>, glyph: Option<&'static str>, action: MenuAction) -> Self {
        MenuEntry::Item {
            label: label.into(),
            glyph,
            action: Some(action),
            danger: false,
            checked: false,
            icon: None,
            submenu: None,
        }
    }
    pub fn danger(label: impl Into<String>, glyph: Option<&'static str>, action: MenuAction) -> Self {
        MenuEntry::Item {
            label: label.into(),
            glyph,
            action: Some(action),
            danger: true,
            checked: false,
            icon: None,
            submenu: None,
        }
    }
    pub fn header(title: impl Into<String>, subtitle: Option<String>, icon: Option<IconRef>) -> Self {
        MenuEntry::Header {
            title: title.into(),
            subtitle,
            icon,
        }
    }
    pub fn separator() -> Self {
        MenuEntry::Separator
    }
    pub fn submenu(label: impl Into<String>, glyph: Option<&'static str>, children: Vec<MenuEntry>) -> Self {
        MenuEntry::Item {
            label: label.into(),
            glyph,
            action: None,
            danger: false,
            checked: false,
            icon: None,
            submenu: Some(children),
        }
    }
    pub fn radio(label: impl Into<String>, checked: bool, action: MenuAction) -> Self {
        MenuEntry::Item {
            label: label.into(),
            glyph: None,
            action: Some(action),
            danger: false,
            checked,
            icon: None,
            submenu: None,
        }
    }
}

pub enum RowKind {
    Item {
        glyph: Option<&'static str>,
        action: Option<MenuAction>,
        danger: bool,
        checked: bool,
        icon: Option<IconRef>,
    },
    Header {
        icon: Option<IconRef>,
    },
    Separator,
}

pub struct RowLayout {
    /// Row bounds relative to the frame top-left (DIPs).
    pub y: f32,
    pub h: f32,
    pub kind: RowKind,
    pub submenu: Option<Vec<MenuEntry>>,
    pub label: Option<TextLayout>,
    pub title: Option<TextLayout>,
    pub subtitle: Option<TextLayout>,
    /// Text block width (DIPs) used for header alignment.
    pub text_w: f32,
}

pub struct MenuWindow {
    pub hwnd: HWND,
    canvas: LayeredCanvas,
    pub rows: Vec<RowLayout>,
    /// Frame top-left in canvas-local physical pixels.
    frame_cx: f32,
    frame_cy: f32,
    frame_px_w: f32,
    frame_px_h: f32,
    /// Frame top-left on screen (physical pixels).
    pub frame_x: i32,
    pub frame_y: i32,
    /// Frame size in DIPs.
    pub frame_w: f32,
    pub frame_h: f32,
    /// Canvas origin on screen.
    pub canvas_x: i32,
    pub canvas_y: i32,
    pub scale: f64,
    pub hovered: Option<usize>,
}

impl Drop for MenuWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

unsafe extern "system" fn menu_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                if let Some((x, y)) = cursor_pos() {
                    let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
                    if dock != 0 {
                        let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_MENU_POINTER, WPARAM(0), make_lparam_xy(x, y));
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some((x, y)) = cursor_pos() {
                    let dock = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as isize;
                    if dock != 0 {
                        let _ = PostMessageW(Some(HWND(dock as *mut core::ffi::c_void)), WM_APP_MENU_CLICK, WPARAM(0), make_lparam_xy(x, y));
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn build_rows(entries: Vec<MenuEntry>, scale: f64, text: &TextEngine) -> Option<(Vec<RowLayout>, f32, f32)> {
    let s = scale as f32;
    let mut rows = Vec::with_capacity(entries.len());
    let mut max_w = 0.0f32;
    let mut y = FRAME_PADDING;
    for entry in entries {
        match entry {
            MenuEntry::Separator => {
                rows.push(RowLayout {
                    y,
                    h: 9.0,
                    kind: RowKind::Separator,
                    submenu: None,
                    label: None,
                    title: None,
                    subtitle: None,
                    text_w: 0.0,
                });
                y += 9.0;
            }
            MenuEntry::Item { label, glyph, action, danger, checked, icon, submenu } => {
                let layout = text.layout(&label, "Segoe UI", FONT_SIZE * s, FontWeight::Regular, None, false);
                let text_w = layout.as_ref().map(|l| l.width() / s).unwrap_or(0.0);
                let text_h = layout.as_ref().map(|l| l.height() / s).unwrap_or(17.0);
                let has_submenu = submenu.is_some();
                let w = ITEM_PAD_X + ICON_BOX + ICON_GAP + text_w + if has_submenu { 6.0 + ICON_BOX } else { 0.0 } + ITEM_PAD_X;
                let h = ITEM_HEIGHT.max(text_h + 14.0);
                max_w = max_w.max(w);
                rows.push(RowLayout {
                    y,
                    h,
                    kind: RowKind::Item { glyph, action, danger, checked, icon },
                    submenu,
                    label: layout,
                    title: None,
                    subtitle: None,
                    text_w,
                });
                y += h;
            }
            MenuEntry::Header { title, subtitle, icon } => {
                let has_icon = icon.is_some();
                let title_layout = text.layout(&title, "Segoe UI", FONT_SIZE * s, FontWeight::SemiBold, Some(HEADER_MAX_TEXT * s), true);
                let sub_layout = subtitle
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .and_then(|st| text.layout(st, "Segoe UI", SUB_FONT_SIZE * s, FontWeight::Regular, Some(HEADER_MAX_TEXT * s), true));
                let tw = title_layout.as_ref().map(|l| l.width() / s).unwrap_or(0.0);
                let sw = sub_layout.as_ref().map(|l| l.width() / s).unwrap_or(0.0);
                let th = title_layout.as_ref().map(|l| l.height() / s).unwrap_or(17.0);
                let sh = sub_layout.as_ref().map(|l| l.height() / s).unwrap_or(0.0);
                let text_w = tw.max(sw);
                let content_h = th + if sub_layout.is_some() { 1.0 + sh } else { 0.0 };
                let w = ITEM_PAD_X + if has_icon { HEADER_ICON + HEADER_GAP } else { 0.0 } + text_w + ITEM_PAD_X;
                let h = content_h.max(if has_icon { HEADER_ICON } else { 0.0 }) + 12.0;
                max_w = max_w.max(w);
                rows.push(RowLayout {
                    y,
                    h,
                    kind: RowKind::Header { icon },
                    submenu: None,
                    label: None,
                    title: title_layout,
                    subtitle: sub_layout,
                    text_w,
                });
                y += h;
            }
        }
    }
    let frame_w = (max_w + 2.0 * FRAME_PADDING).max(MIN_WIDTH).ceil();
    let frame_h = (y + FRAME_PADDING).ceil();
    Some((rows, frame_w, frame_h))
}

impl MenuWindow {
    /// Creates a hidden menu window with the given entries laid out at `scale`.
    pub fn create(entries: Vec<MenuEntry>, scale: f64, text: &TextEngine, dock_hwnd: isize) -> Option<MenuWindow> {
        let (rows, frame_w, frame_h) = build_rows(entries, scale, text)?;
        register_window_class(MENU_CLASS, Some(menu_wndproc));
        let hwnd = create_popup_window(
            MENU_CLASS,
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
            WS_POPUP,
        )?;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, dock_hwnd);
        }
        let s = scale as f32;
        let canvas_w = ((frame_w + MARGIN_L + MARGIN_R) * s).ceil() as i32;
        let canvas_h = ((frame_h + MARGIN_T + MARGIN_B) * s).ceil() as i32;
        Some(MenuWindow {
            hwnd,
            canvas: LayeredCanvas::new(canvas_w.max(1), canvas_h.max(1))?,
            rows,
            frame_cx: MARGIN_L * s,
            frame_cy: MARGIN_T * s,
            frame_px_w: frame_w * s,
            frame_px_h: frame_h * s,
            frame_x: 0,
            frame_y: 0,
            frame_w,
            frame_h,
            canvas_x: 0,
            canvas_y: 0,
            scale,
            hovered: None,
        })
    }

    /// Places the menu frame's top-left at a physical screen position and
    /// clamps it inside the given work area.
    pub fn place(&mut self, frame_x: i32, frame_y: i32, work: Option<crate::positioning::ScreenBounds>) {
        let s = self.scale as i32;
        let mut fx = frame_x;
        let mut fy = frame_y;
        if let Some(w) = work {
            let (wl, wt, wr, wb) = (w.min_x as i32, w.min_y as i32, w.max_x() as i32, w.max_y() as i32);
            let fw = self.frame_px_w.ceil() as i32;
            let fh = self.frame_px_h.ceil() as i32;
            fx = fx.clamp(wl + 4, (wr - fw - 4).max(wl + 4));
            fy = fy.clamp(wt + 4, (wb - fh - 4).max(wt + 4));
        }
        let _ = s;
        self.frame_x = fx;
        self.frame_y = fy;
        let mcx = (self.frame_cx).round() as i32;
        let mcy = (self.frame_cy).round() as i32;
        self.canvas_x = fx - mcx;
        self.canvas_y = fy - mcy;
    }

    pub fn row_at(&self, screen_x: i32, screen_y: i32) -> Option<usize> {
        let s = self.scale as f32;
        let local_x = (screen_x - self.frame_x) as f32 / s;
        let local_y = (screen_y - self.frame_y) as f32 / s;
        if local_x < FRAME_PADDING || local_x > self.frame_w - FRAME_PADDING {
            return None;
        }
        for (i, row) in self.rows.iter().enumerate() {
            if local_y >= row.y + 1.0 && local_y < row.y + row.h - 1.0 {
                return if matches!(row.kind, RowKind::Item { .. }) { Some(i) } else { None };
            }
        }
        None
    }

    pub fn contains_screen_point(&self, screen_x: i32, screen_y: i32) -> bool {
        let s = self.scale as f32;
        let local_x = (screen_x - self.frame_x) as f32 / s;
        let local_y = (screen_y - self.frame_y) as f32 / s;
        local_x >= 0.0 && local_y >= 0.0 && local_x <= self.frame_w && local_y <= self.frame_h
    }

    pub fn row_action(&self, row: usize) -> Option<MenuAction> {
        match &self.rows.get(row)?.kind {
            RowKind::Item { action, .. } => action.clone(),
            _ => None,
        }
    }

    pub fn row_has_submenu(&self, row: usize) -> bool {
        self.rows.get(row).map(|r| r.submenu.is_some()).unwrap_or(false)
    }

    pub fn hide(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Renders the menu (shadow, frame, rows) and presents it on screen.
    pub fn render(&mut self, colors: &MenuColors, icons: &mut IconCache, text: &mut TextEngine, tint: Option<[u8; 3]>) {
        let s = self.scale as f32;
        let cw = self.canvas.width;
        let ch = self.canvas.height;
        let Some(mut pix) = Pixmap::new(cw as u32, ch as u32) else {
            return;
        };
        let fx = self.frame_cx;
        let fy = self.frame_cy;
        let fw = self.frame_px_w;
        let fh = self.frame_px_h;
        let radius = colors.radius as f32 * s;

        // Soft shadow: offset (0, 3), blur 9, color #29000000.
        let shadow = ShadowSpec {
            color: ThemeColor::new(0x29, 0, 0, 0),
            blur: 9.0,
            spread: 0.0,
            offset_x: 0.0,
            offset_y: 3.0,
        };
        draw_box_shadow(&mut pix, fx, fy, fw, fh, radius, &shadow, self.scale);

        fill_round_rect(&mut pix, fx, fy, fw, fh, radius, colors.background);
        stroke_round_rect_inside(&mut pix, fx, fy, fw, fh, radius, colors.border, 1.0 * s);

        // Store layouts by pointer index into rows (labels/titles/subtitles) to draw after shapes.
        enum LayoutRef {
            Label(usize),
            Title(usize),
            Subtitle(usize),
        }
        let mut jobs: Vec<(f32, f32, LayoutRef, ThemeColor)> = Vec::new();

        for (i, row) in self.rows.iter().enumerate() {
            let row_y = fy + row.y * s;
            let row_h = row.h * s;
            let hovered = self.hovered == Some(i);
            match &row.kind {
                RowKind::Separator => {
                    let x = fx + (FRAME_PADDING + 8.0) * s;
                    let w = fw - 2.0 * (FRAME_PADDING + 8.0) * s;
                    fill_rect(&mut pix, x, row_y + 4.0 * s, w, 1.0 * s, colors.separator);
                }
                RowKind::Item { glyph, danger, checked, icon, .. } => {
                    let ix = fx + FRAME_PADDING * s;
                    let iy = row_y + 1.0 * s;
                    let iw = fw - 2.0 * FRAME_PADDING * s;
                    let ih = row_h - 2.0 * s;
                    if hovered {
                        let bg = if *danger { colors.danger_hover } else { colors.hover };
                        fill_round_rect(&mut pix, ix, iy, iw, ih, colors.item_radius as f32 * s, bg);
                    }
                    let fg = if *danger { colors.danger } else { colors.foreground };
                    let icon_x = fx + (FRAME_PADDING + ITEM_PAD_X) * s;
                    let icon_y = row_y + (row_h - ICON_BOX * s) / 2.0;
                    if *checked {
                        // Radio check in the icon column.
                        glyphs::draw_glyph(&mut pix, glyphs::CHECK, icon_x, icon_y, ICON_BOX * s, fg, 2.0);
                    } else if let Some(g) = glyph {
                        glyphs::draw_glyph(&mut pix, g, icon_x, icon_y, ICON_BOX * s, fg, 1.4);
                    } else if let Some(icon_ref) = icon {
                        let target = (ICON_BOX * s).round() as u32;
                        if let Some(img) = icons.get(&icon_ref.id, &icon_ref.source, None, target) {
                            draw_bitmap_fit(&mut pix, img.as_ref().as_ref(), icon_x, icon_y, ICON_BOX * s, ICON_BOX * s, 1.0);
                        }
                    }
                    let label_x = fx + (FRAME_PADDING + ITEM_PAD_X + ICON_BOX + ICON_GAP) * s;
                    if let Some(layout) = &row.label {
                        let label_y = row_y + (row_h - layout.height()) / 2.0;
                        jobs.push((label_x, label_y, LayoutRef::Label(i), fg));
                    }
                    if row.submenu.is_some() {
                        let chev_x = fx + (self.frame_w - FRAME_PADDING - ITEM_PAD_X - ICON_BOX) * s;
                        let chev_y = row_y + (row_h - ICON_BOX * s) / 2.0;
                        let chev_color = if hovered { colors.foreground } else { colors.secondary };
                        glyphs::draw_glyph(&mut pix, glyphs::CHEVRON, chev_x, chev_y, ICON_BOX * s, chev_color, 1.5);
                    }
                }
                RowKind::Header { icon } => {
                    let content_x = fx + (FRAME_PADDING + ITEM_PAD_X) * s;
                    let content_y = row_y + 6.0 * s;
                    let content_h = row_h - 12.0 * s;
                    let mut text_x = content_x;
                    if let Some(icon_ref) = icon {
                        let target = (HEADER_ICON * s).round() as u32;
                        if let Some(img) = icons.get(&icon_ref.id, &icon_ref.source, tint, target) {
                            let size = HEADER_ICON * s;
                            let iy = content_y + (content_h - size) / 2.0;
                            draw_bitmap_rect(&mut pix, img.as_ref().as_ref(), content_x, iy, size, size, 1.0, tiny_skia::FilterQuality::Bilinear);
                        }
                        text_x += (HEADER_ICON + HEADER_GAP) * s;
                    }
                    let th = row.title.as_ref().map(|l| l.height()).unwrap_or(0.0);
                    let sh = row.subtitle.as_ref().map(|l| l.height() + s).unwrap_or(0.0);
                    let total = th + sh;
                    let y0 = content_y + (content_h - total) / 2.0;
                    if row.title.is_some() {
                        jobs.push((text_x, y0, LayoutRef::Title(i), colors.foreground));
                    }
                    if row.subtitle.is_some() {
                        jobs.push((text_x, y0 + th + s, LayoutRef::Subtitle(i), colors.secondary));
                    }
                }
            }
        }

        for (x, y, lref, color) in jobs {
            let layout = match lref {
                LayoutRef::Label(i) => self.rows[i].label.as_ref(),
                LayoutRef::Title(i) => self.rows[i].title.as_ref(),
                LayoutRef::Subtitle(i) => self.rows[i].subtitle.as_ref(),
            };
            if let Some(layout) = layout {
                let _ = text.draw(&mut pix, x, y, layout, color);
            }
        }
        self.canvas.copy_from_pixmap(&pix);
        super::debug_dump_canvas(&self.canvas, "menu");
        self.canvas.present(self.hwnd, self.canvas_x, self.canvas_y);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

/// Screen position of the left mouse button for a menu row, exposed for tests.
#[allow(dead_code)]
pub fn slot_debug_label(slot: Slot) -> String {
    format!("{slot:?}")
}

#[allow(dead_code)]
fn _unused(lparam: LPARAM) -> (i32, i32) {
    lparam_xy(lparam)
}
