//! Native dialogs: a dark themed text prompt (rename, theme name) and
//! standard Windows message boxes for warnings.

use crate::win32::layered::register_window_class;
use crate::win32::util::{from_wide, primary_work_area, wide};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, InvalidateRect,
    ReleaseDC, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DRAW_TEXT_FORMAT,
    DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FONT_CHARSET, HDC,
    HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetWindowLongPtrW,
    GetWindowTextW, IsWindow, LoadCursorW, MessageBoxW, PostQuitMessage, SendMessageW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, IDC_ARROW, IDC_HAND,
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CLOSE, WM_COMMAND,
    WM_CREATE, WM_CTLCOLOREDIT, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT,
    WM_SETFONT, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

const DIALOG_CLASS: &str = "CedroDockPromptDialog";

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Btn {
    None,
    Ok,
    Cancel,
}

struct PromptState {
    title: String,
    edit: HWND,
    edit_font: HFONT,
    title_font: HFONT,
    msg_font: HFONT,
    btn_font: HFONT,
    bg_brush: windows::Win32::Graphics::Gdi::HBRUSH,
    edit_brush: windows::Win32::Graphics::Gdi::HBRUSH,
    result: Option<String>,
    done: bool,
    hover: Btn,
    pressed: Btn,
    scale: f32,
    ok_rect: (i32, i32, i32, i32),
    cancel_rect: (i32, i32, i32, i32),
    mouse_leave_tracked: bool,
    ok_text: String,
    cancel_text: String,
    show_cancel: bool,
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

fn make_font(size_dip: f32, weight: i32, scale: f32) -> HFONT {
    let height = -px(size_dip, scale).max(8);
    let face = wide("Segoe UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            FONT_CHARSET(DEFAULT_CHARSET.0),
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            FF_DONTCARE.0 as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

fn paint_text(hdc: HDC, text: &str, rect: &mut RECT, color: COLORREF, font: HFONT, flags: DRAW_TEXT_FORMAT) {
    unsafe {
        let old = SelectObject(hdc, HGDIOBJ(font.0));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut buf: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(hdc, &mut buf, rect, flags);
        SelectObject(hdc, old);
    }
}

fn fill_round_rect_gdi(hdc: HDC, rect: (i32, i32, i32, i32), radius: i32, fill: COLORREF, border: Option<COLORREF>) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = match border {
            Some(c) => CreatePen(PS_SOLID, 1, c),
            None => CreatePen(PS_SOLID, 1, fill),
        };
        let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
        let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
        let _ = RoundRect(hdc, rect.0, rect.1, rect.2, rect.3, radius * 2, radius * 2);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

fn accept(state: &mut PromptState) {
    unsafe {
        let mut buf = [0u16; 2048];
        let len = GetWindowTextW(state.edit, &mut buf);
        let text = if len > 0 { from_wide(&buf[..len as usize]) } else { String::new() };
        state.result = Some(text);
    }
    state.done = true;
}

fn cancel(state: &mut PromptState) {
    state.result = None;
    state.done = true;
}

unsafe extern "system" fn prompt_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return LRESULT(1);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PromptState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);
                let bg = CreateSolidBrush(rgb(0x1B, 0x1B, 0x1F));
                FillRect(hdc, &client, bg);
                let _ = DeleteObject(HGDIOBJ(bg.0));
                let s = state.scale;
                // Title
                let mut r = RECT { left: px(24.0, s), top: px(22.0, s), right: client.right - px(24.0, s), bottom: px(50.0, s) };
                paint_text(hdc, &state.title, &mut r, rgb(0xF2, 0xF2, 0xF5), state.title_font, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                // Buttons
                let draw_button = |rect: (i32, i32, i32, i32), label: &str, accent: bool, hover: bool, pressed: bool| {
                    let (fill, border, text) = if accent {
                        let f = if pressed { rgb(0x3A, 0x82, 0xE0) } else if hover { rgb(0x6A, 0xAC, 0xFF) } else { rgb(0x4C, 0x9A, 0xFF) };
                        (f, None, rgb(255, 255, 255))
                    } else {
                        let f = if pressed { rgb(0x27, 0x27, 0x2D) } else if hover { rgb(0x37, 0x37, 0x3F) } else { rgb(0x2D, 0x2D, 0x34) };
                        (f, Some(rgb(0x2F, 0x2F, 0x36)), rgb(0xF2, 0xF2, 0xF5))
                    };
                    fill_round_rect_gdi(hdc, rect, px(6.0, s), fill, border);
                    let mut tr = RECT { left: rect.0, top: rect.1 + 1, right: rect.2, bottom: rect.3 };
                    paint_text(hdc, label, &mut tr, text, state.btn_font, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                };
                if state.show_cancel {
                    draw_button(state.cancel_rect, &state.cancel_text, false, state.hover == Btn::Cancel, state.pressed == Btn::Cancel);
                }
                draw_button(state.ok_rect, &state.ok_text, true, state.hover == Btn::Ok, state.pressed == Btn::Ok);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
                SetBkColor(hdc, rgb(0x2D, 0x2D, 0x34));
                SetTextColor(hdc, rgb(0xF2, 0xF2, 0xF5));
                LRESULT(state.edit_brush.0 as isize)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 as usize & 0xFFFF) as u16 as i16 as i32;
                let y = ((lparam.0 as usize >> 16) & 0xFFFF) as u16 as i16 as i32;
                let inside = |r: (i32, i32, i32, i32)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3;
                let new_hover = if inside(state.ok_rect) {
                    Btn::Ok
                } else if state.show_cancel && inside(state.cancel_rect) {
                    Btn::Cancel
                } else {
                    Btn::None
                };
                if new_hover != state.hover {
                    state.hover = new_hover;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                if !state.mouse_leave_tracked {
                    state.mouse_leave_tracked = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                SetCursor(Some(LoadCursorW(None, IDC_HAND).unwrap_or_default()));
                LRESULT(0)
            }
            WM_MOUSELEAVE_MSG => {
                state.mouse_leave_tracked = false;
                if state.hover != Btn::None {
                    state.hover = Btn::None;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 as usize & 0xFFFF) as u16 as i16 as i32;
                let y = ((lparam.0 as usize >> 16) & 0xFFFF) as u16 as i16 as i32;
                let inside = |r: (i32, i32, i32, i32)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3;
                state.pressed = if inside(state.ok_rect) {
                    Btn::Ok
                } else if state.show_cancel && inside(state.cancel_rect) {
                    Btn::Cancel
                } else {
                    Btn::None
                };
                if state.pressed != Btn::None {
                    SetCapture(hwnd);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 as usize & 0xFFFF) as u16 as i16 as i32;
                let y = ((lparam.0 as usize >> 16) & 0xFFFF) as u16 as i16 as i32;
                let inside = |r: (i32, i32, i32, i32)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3;
                let pressed = state.pressed;
                state.pressed = Btn::None;
                let _ = ReleaseCapture();
                let _ = InvalidateRect(Some(hwnd), None, false);
                if pressed == Btn::Ok && inside(state.ok_rect) {
                    accept(state);
                    let _ = DestroyWindow(hwnd);
                } else if pressed == Btn::Cancel && state.show_cancel && inside(state.cancel_rect) {
                    cancel(state);
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                cancel(state);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Shows a modal text prompt. Returns the entered text, or None when cancelled.
#[allow(clippy::too_many_arguments)]
pub fn prompt_text(title: &str, message: &str, initial: &str, ok_text: &str, cancel_text: &str, show_cancel: bool, topmost: bool) -> Option<String> {
    register_window_class(DIALOG_CLASS, Some(prompt_wndproc));
    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let class_w = wide(DIALOG_CLASS);
        let title_w = wide(title);

        // Measure the message with a temporary DC to size the window.
        let screen_dc = GetDC(None);
        let dummy_scale = 1.0f32;
        let msg_font_tmp = make_font(13.0, 400, dummy_scale);
        let msg_w = px(392.0, dummy_scale);
        let mut msg_rect = RECT { left: 0, top: 0, right: msg_w, bottom: 0 };
        if !message.is_empty() {
            SelectObject(screen_dc, HGDIOBJ(msg_font_tmp.0));
            let mut buf: Vec<u16> = message.encode_utf16().collect();
            DrawTextW(screen_dc, &mut buf, &mut msg_rect, DT_CALCRECT | DT_WORDBREAK | DT_LEFT);
        }
        let _ = DeleteObject(HGDIOBJ(msg_font_tmp.0));
        let _ = ReleaseDC(None, screen_dc);

        let msg_h = msg_rect.bottom - msg_rect.top;
        // Layout (at 100% DPI; scaled below once the window's DPI is known).
        let base_height = if message.is_empty() {
            22 + 24 + 14 + 32 + 18 + 30 + 22
        } else {
            22 + 24 + 10 + msg_h + 14 + 32 + 18 + 30 + 22
        };
        let width = 440;
        let height = base_height;

        let state = Box::new(PromptState {
            title: title.to_string(),
            edit: HWND::default(),
            edit_font: HFONT::default(),
            title_font: HFONT::default(),
            msg_font: HFONT::default(),
            btn_font: HFONT::default(),
            bg_brush: windows::Win32::Graphics::Gdi::HBRUSH::default(),
            edit_brush: CreateSolidBrush(rgb(0x2D, 0x2D, 0x34)),
            result: None,
            done: false,
            hover: Btn::None,
            pressed: Btn::None,
            scale: 1.0,
            ok_rect: (0, 0, 0, 0),
            cancel_rect: (0, 0, 0, 0),
            mouse_leave_tracked: false,
            ok_text: ok_text.to_string(),
            cancel_text: cancel_text.to_string(),
            show_cancel,
        });
        let state_ptr = Box::into_raw(state);

        let ex_style = if topmost { WS_EX_TOOLWINDOW | WS_EX_TOPMOST } else { WS_EX_TOOLWINDOW };
        let hwnd = match CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            width,
            height,
            None,
            None,
            Some(hinstance.into()),
            Some(state_ptr as *const core::ffi::c_void),
        ) {
            Ok(h) => h,
            Err(_) => {
                drop(Box::from_raw(state_ptr));
                return None;
            }
        };

        // Rounded corners on Windows 11.
        let corner: i32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const i32 as *const core::ffi::c_void, 4);

        let state = &mut *state_ptr;
        let scale = crate::win32::util::dpi_scale(hwnd) as f32;
        state.scale = scale;
        state.title_font = make_font(17.0, 600, scale);
        state.msg_font = make_font(13.0, 400, scale);
        state.btn_font = make_font(13.0, 600, scale);
        state.edit_font = make_font(13.0, 400, scale);

        // Compute scaled layout.
        let w_px = px(width as f32, scale);
        let mut content_top = px(22.0 + 24.0, scale);
        let mut msg_rect_scaled = RECT::default();
        if !message.is_empty() {
            content_top += px(10.0, scale);
            let mut r = RECT { left: px(24.0, scale), top: content_top, right: w_px - px(24.0, scale), bottom: content_top };
            let tmp_dc = GetDC(Some(hwnd));
            SelectObject(tmp_dc, HGDIOBJ(state.msg_font.0));
            let mut buf: Vec<u16> = message.encode_utf16().collect();
            DrawTextW(tmp_dc, &mut buf, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_LEFT);
            let _ = ReleaseDC(Some(hwnd), tmp_dc);
            msg_rect_scaled = r;
            content_top = r.bottom + px(14.0, scale);
        }
        let edit_h = px(32.0, scale);
        let edit_rect = RECT { left: px(24.0, scale), top: content_top, right: w_px - px(24.0, scale), bottom: content_top + edit_h };
        let buttons_top = edit_rect.bottom + px(18.0, scale);
        let btn_h = px(32.0, scale);
        let btn_w = px(96.0, scale);
        let ok_rect = (w_px - px(24.0, scale) - btn_w, buttons_top, w_px - px(24.0, scale), buttons_top + btn_h);
        let cancel_rect = (ok_rect.0 - px(8.0, scale) - btn_w, buttons_top, ok_rect.0 - px(8.0, scale), buttons_top + btn_h);
        let h_px = buttons_top + btn_h + px(22.0, scale);
        state.ok_rect = ok_rect;
        state.cancel_rect = cancel_rect;

        // Center on the primary work area.
        let (cx, cy) = match primary_work_area() {
            Some(w) => (
                ((w.min_x + w.width / 2.0) as i32 - w_px / 2).max(0),
                ((w.min_y + w.height / 2.0) as i32 - h_px / 2).max(0),
            ),
            None => (100, 100),
        };
        let _ = SetWindowPos(hwnd, None, cx, cy, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);

        // Create the single-line edit control.
        let edit_class = wide("EDIT");
        let edit_text = wide(initial);
        let edit = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WS_EX_CLIENTEDGE,
            PCWSTR(edit_class.as_ptr()),
            PCWSTR(edit_text.as_ptr()),
            WS_CHILD | WS_VISIBLE | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0x0080), // ES_AUTOHSCROLL
            edit_rect.left,
            edit_rect.top,
            edit_rect.right - edit_rect.left,
            edit_rect.bottom - edit_rect.top,
            Some(hwnd),
            None,
            Some(hinstance.into()),
            None,
        )
        .unwrap_or_default();
        state.edit = edit;
        if !edit.0.is_null() {
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(state.edit_font.0 as usize)), Some(LPARAM(1)));
            SendMessageW(edit, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1)));
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if !edit.0.is_null() {
            let _ = SetFocus(Some(edit));
        }

        // Modal message loop.
        loop {
            let mut msg = MSG::default();
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            if state.done {
                break;
            }
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u16;
                if vk == VK_RETURN.0 {
                    accept(state);
                    let _ = DestroyWindow(hwnd);
                    continue;
                }
                if vk == VK_ESCAPE.0 {
                    cancel(state);
                    let _ = DestroyWindow(hwnd);
                    continue;
                }
            }
            if msg.message == WM_COMMAND {
                // Edit notifications are ignored; activation is handled above.
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        // Drain the WM_QUIT posted by WM_DESTROY so it does not end the app loop.
        let mut dummy = MSG::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut dummy, None, 0x0012, 0x0012, windows::Win32::UI::WindowsAndMessaging::PM_REMOVE);

        let result = (*state_ptr).result.clone();
        // Free GDI objects and the state box.
        let state = Box::from_raw(state_ptr);
        for f in [state.title_font, state.msg_font, state.btn_font, state.edit_font] {
            if !f.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(f.0));
            }
        }
        if !state.edit_brush.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(state.edit_brush.0));
        }
        if !state.bg_brush.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(state.bg_brush.0));
        }
        let _ = msg_rect_scaled;
        result
    }
}

/// Standard Windows warning message box (program-not-found, single instance).
pub fn warning_box(text: &str, title: &str) {
    let t = wide(text);
    let c = wide(title);
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(t.as_ptr()),
            PCWSTR(c.as_ptr()),
            MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}

#[allow(dead_code)]
fn _unused() {
    let _ = wide("");
    let _ = CreateSolidBrush;
    let _ = IDC_ARROW;
    let _ = PWSTR(std::ptr::null_mut());
    let _ = WS_EX_TOPMOST;
    let _ = WM_CREATE;
    let _ = GetWindowLongPtrW;
}
