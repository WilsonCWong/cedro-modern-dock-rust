//! Small Win32 utility helpers shared across the native UI layer.

use crate::positioning::ScreenBounds;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST, HMONITOR};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, IsWindowVisible, SystemParametersInfoW, SPI_GETWORKAREA,
};

/// NUL-terminated UTF-16 buffer.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decodes UTF-16 up to the first NUL.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Screen coordinate of a window's parent client-area origin. The dock is
/// parented to the desktop window (Progman/WorkerW), which spans the virtual
/// screen with a non-zero origin on multi-monitor setups; SetWindowPos and
/// SetLayeredWindowAttributes-family calls for such a window take coordinates
/// relative to that origin, while GetWindowRect keeps returning screen
/// coordinates.
pub fn parent_client_origin(hwnd: HWND) -> (i32, i32) {
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_PARENT};
    let parent = unsafe { GetAncestor(hwnd, GA_PARENT) };
    if parent.0.is_null() {
        return (0, 0);
    }
    let mut pt = POINT::default();
    if unsafe { ClientToScreen(parent, &mut pt) }.as_bool() {
        (pt.x, pt.y)
    } else {
        (0, 0)
    }
}

/// Moves/resizes a window using screen coordinates, compensating for a
/// parented window's client-area offset.
pub fn set_window_screen_rect(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, flags: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS) {
    use windows::Win32::UI::WindowsAndMessaging::SetWindowPos;
    let (ox, oy) = parent_client_origin(hwnd);
    unsafe {
        let _ = SetWindowPos(hwnd, None, x - ox, y - oy, w, h, flags);
    }
}

pub fn hwnd_opt(h: isize) -> Option<HWND> {
    if h == 0 {
        None
    } else {
        Some(HWND(h as *mut core::ffi::c_void))
    }
}

pub fn hwnd_raw(h: HWND) -> isize {
    h.0 as isize
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}

pub fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r).ok()? };
    Some(r)
}

pub fn is_window_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// True when the window is cloaked (hidden by the shell, e.g. Win+D).
pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
    };
    ok && cloaked != 0
}

/// Visual bounds of the primary screen (work area, excluding the taskbar) in
/// device pixels.
pub fn primary_work_area() -> Option<ScreenBounds> {
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut core::ffi::c_void), Default::default()).ok()?;
    }
    Some(ScreenBounds {
        min_x: r.left as f64,
        min_y: r.top as f64,
        width: (r.right - r.left) as f64,
        height: (r.bottom - r.top) as f64,
    })
}

fn monitor_info(hmon: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(hmon, &mut info).as_bool() } {
        Some(info)
    } else {
        None
    }
}

/// Work area of the monitor containing the given physical screen point.
pub fn work_area_for_point(x: i32, y: i32) -> Option<ScreenBounds> {
    let hmon = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    let info = monitor_info(hmon)?;
    let r = info.rcWork;
    Some(ScreenBounds {
        min_x: r.left as f64,
        min_y: r.top as f64,
        width: (r.right - r.left) as f64,
        height: (r.bottom - r.top) as f64,
    })
}

/// Work area of the monitor containing the given screen rectangle.
pub fn work_area_for_rect(r: RECT) -> Option<ScreenBounds> {
    work_area_for_point((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

/// DPI scale factor (physical pixels per DIP) for a window; 1.0 when unknown.
pub fn dpi_scale(hwnd: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 }
}

pub fn loword(v: usize) -> u16 {
    (v & 0xFFFF) as u16
}
pub fn hiword(v: usize) -> u16 {
    ((v >> 16) & 0xFFFF) as u16
}
/// Signed 16-bit coordinates packed into an LPARAM (e.g. WM_MOUSEMOVE).
pub fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let v = lparam.0 as usize;
    let x = (v & 0xFFFF) as u16 as i16 as i32;
    let y = ((v >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}
pub fn make_lparam_xy(x: i32, y: i32) -> LPARAM {
    LPARAM((((y as u16 as u32) << 16) | (x as u16 as u32)) as isize)
}
pub fn make_wparam_xy(x: i32, y: i32) -> WPARAM {
    WPARAM((((y as u16 as u32) << 16) | (x as u16 as u32)) as usize)
}
pub fn lresult(v: isize) -> LRESULT {
    LRESULT(v)
}
