//! Passive low-level mouse-button observer, installed only while a dock menu
//! is open. The hook callback only queues the button-down coordinates to the
//! dock window; it never swallows input, so outside clicks dismiss the menu
//! without consuming the click.

use super::util::make_lparam_xy;
use crate::dock::messages::WM_APP_MENU_OUTSIDE_CLICK;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT, WH_MOUSE_LL,
};

static HOOK_TARGET: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            // WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN
            let msg = wparam.0 as u32;
            if matches!(msg, 0x0201 | 0x0204 | 0x0207 | 0x020B) {
                let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                let target = HOOK_TARGET.load(Ordering::SeqCst);
                if target != 0 {
                    let _ = PostMessageW(
                        Some(windows::Win32::Foundation::HWND(target as *mut core::ffi::c_void)),
                        WM_APP_MENU_OUTSIDE_CLICK,
                        WPARAM(0),
                        make_lparam_xy(info.pt.x, info.pt.y),
                    );
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

pub struct MouseClickObserver {
    hook: HHOOK,
}

impl MouseClickObserver {
    /// Installs the observer; button-downs anywhere are reported to `target_hwnd`.
    pub fn try_create(target_hwnd: isize) -> Option<MouseClickObserver> {
        HOOK_TARGET.store(target_hwnd, Ordering::SeqCst);
        let hook = unsafe {
            let module = GetModuleHandleW(None).ok();
            SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), module.map(|m| m.into()), 0)
        };
        match hook {
            Ok(h) => Some(MouseClickObserver { hook: h }),
            Err(_) => {
                HOOK_TARGET.store(0, Ordering::SeqCst);
                None
            }
        }
    }
}

impl Drop for MouseClickObserver {
    fn drop(&mut self) {
        HOOK_TARGET.store(0, Ordering::SeqCst);
        unsafe {
            let _ = UnhookWindowsHookEx(self.hook);
        }
    }
}
