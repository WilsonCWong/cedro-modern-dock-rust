//! Per-pixel-alpha layered windows presented through `UpdateLayeredWindow`.
//! Rendering happens on the CPU into a small top-down 32-bit DIB; only frames
//! that actually change are presented, so an idle dock costs ~0% CPU.

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA, WNDPROC};

/// A GDI memory DC with a top-down 32-bit BGRA DIB section.
pub struct LayeredCanvas {
    pub width: i32,
    pub height: i32,
    hdc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
}

impl LayeredCanvas {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let width = width.max(1);
        let height = height.max(1);
        unsafe {
            let hdc = CreateCompatibleDC(None);
            if hdc.0.is_null() {
                return None;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(_) => {
                    let _ = DeleteDC(hdc);
                    return None;
                }
            };
            if bitmap.0.is_null() || bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(hdc);
                return None;
            }
            let old_bitmap = SelectObject(hdc, HGDIOBJ(bitmap.0));
            Some(LayeredCanvas {
                width,
                height,
                hdc,
                bitmap,
                old_bitmap,
                bits: bits as *mut u8,
            })
        }
    }

    /// Recreates the DIB when the requested size changed.
    pub fn ensure_size(&mut self, width: i32, height: i32) -> bool {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return true;
        }
        match LayeredCanvas::new(width, height) {
            Some(new_canvas) => {
                *self = new_canvas;
                true
            }
            None => false,
        }
    }

    pub fn hdc(&self) -> HDC {
        self.hdc
    }

    /// Saves the current DIB contents as a straight-alpha PNG (debug aid).
    pub fn save_png(&self, path: &std::path::Path) -> bool {
        if self.bits.is_null() {
            return false;
        }
        let (w, h) = (self.width as u32, self.height as u32);
        let Some(mut pix) = Pixmap::new(w, h) else {
            return false;
        };
        let src = unsafe { std::slice::from_raw_parts(self.bits, (w * h * 4) as usize) };
        let dst = pix.data_mut();
        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            // DIB is premultiplied BGRA; pixmap is premultiplied RGBA.
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        pix.save_png(path).is_ok()
    }

    /// Clears the DIB to fully transparent.
    pub fn clear(&mut self) {
        if !self.bits.is_null() {
            unsafe {
                std::ptr::write_bytes(self.bits, 0, (self.width as usize) * (self.height as usize) * 4);
            }
        }
    }

    /// Copies a premultiplied RGBA pixmap into the DIB (swapping R and B) and
    /// clears any area of the DIB not covered by the pixmap.
    pub fn copy_from_pixmap(&mut self, pixmap: &Pixmap) {
        let pw = pixmap.width() as i32;
        let ph = pixmap.height() as i32;
        if self.bits.is_null() {
            return;
        }
        unsafe {
            if pw == self.width && ph == self.height {
                let src = pixmap.data();
                let dst = std::slice::from_raw_parts_mut(self.bits, src.len());
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
            } else {
                self.clear();
                let cw = pw.min(self.width).max(0) as usize;
                let ch = ph.min(self.height).max(0) as usize;
                let src = pixmap.data();
                for y in 0..ch {
                    let srow = &src[y * pw as usize * 4..(y * pw as usize + cw) * 4];
                    let drow = std::slice::from_raw_parts_mut(self.bits.add(y * self.width as usize * 4), cw * 4);
                    for (s, d) in srow.chunks_exact(4).zip(drow.chunks_exact_mut(4)) {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                        d[3] = s[3];
                    }
                }
            }
        }
    }

    /// Presents the DIB on a layered window at the given screen position.
    pub fn present(&self, hwnd: HWND, x: i32, y: i32) -> bool {
        self.present_alpha(hwnd, x, y, 255)
    }

    /// Presents the DIB with a whole-window opacity (0..=255) multiplied with
    /// the per-pixel alpha. `x`/`y` are screen coordinates; parented windows
    /// (the dock, owned by the desktop window) expect parent-client
    /// coordinates, which differ from screen coordinates on multi-monitor
    /// setups where the virtual screen starts at a negative origin.
    pub fn present_alpha(&self, hwnd: HWND, x: i32, y: i32, constant_alpha: u8) -> bool {
        if self.hdc.0.is_null() {
            return false;
        }
        let (ox, oy) = crate::win32::util::parent_client_origin(hwnd);
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let dst = POINT { x: x - ox, y: y - oy };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: constant_alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let result = unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.hdc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        match result {
            Ok(()) => true,
            Err(e) => {
                crate::dock::debug_log(&format!(
                    "UpdateLayeredWindow failed hwnd={:X} size={}x{} dst=({},{}) alpha={} err={e:?}",
                    crate::win32::util::hwnd_raw(hwnd),
                    self.width,
                    self.height,
                    x,
                    y,
                    constant_alpha
                ));
                false
            }
        }
    }
}

impl Drop for LayeredCanvas {
    fn drop(&mut self) {
        unsafe {
            if !self.hdc.0.is_null() {
                if !self.old_bitmap.0.is_null() {
                    SelectObject(self.hdc, self.old_bitmap);
                }
                if !self.bitmap.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                }
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

/// Registers a window class (idempotent: an existing class is fine).
pub fn register_window_class(class_name: &str, wndproc: WNDPROC) -> bool {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{RegisterClassExW, WNDCLASSEXW};
    let name = crate::win32::util::wide(class_name);
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: windows::Win32::UI::WindowsAndMessaging::CS_DBLCLKS,
            lpfnWndProc: wndproc,
            hInstance: hinstance.into(),
            lpszClassName: windows::core::PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc) != 0
    }
}

/// Creates a hidden top-level popup window for a registered class.
pub fn create_popup_window(
    class_name: &str,
    ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
) -> Option<HWND> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::CreateWindowExW;
    let class_w = crate::win32::util::wide(class_name);
    let title_w = crate::win32::util::wide("");
    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        CreateWindowExW(
            ex_style,
            windows::core::PCWSTR(class_w.as_ptr()),
            windows::core::PCWSTR(title_w.as_ptr()),
            style,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()
    }
}
