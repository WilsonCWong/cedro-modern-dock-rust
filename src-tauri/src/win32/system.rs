//! Auto-start registration (HKCU Run key) and the single-instance guard.

use super::util::wide;
use std::ffi::c_void;
use windows::Win32::Foundation::{GetLastError, CloseHandle, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "CedroModernDock";
const MUTEX_NAME: &str = r"Global\CedroModernDock_SingleInstance";

/// Returns true if the app is registered for auto-start.
pub fn is_auto_start_enabled() -> bool {
    match winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN_KEY_PATH) {
        Ok(key) => key.get_value::<String, _>(APP_NAME).is_ok(),
        Err(_) => false,
    }
}

/// Registers the app to start on Windows login (value = "\"<exe path>\"").
pub fn enable_auto_start() {
    if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN_KEY_PATH) {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| String::new());
        let _ = key.0.set_value(APP_NAME, &format!("\"{exe}\""));
    }
}

/// Removes the app from auto-start.
pub fn disable_auto_start() {
    if let Ok(key) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY_PATH, winreg::enums::KEY_SET_VALUE) {
        let _ = key.delete_value(APP_NAME);
    }
}

/// Owns the named single-instance mutex. Dropping it releases ownership.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Tries to acquire the single-instance lock. Returns None when another
    /// instance already owns it.
    pub fn try_acquire() -> Option<SingleInstanceGuard> {
        let name = wide(MUTEX_NAME);
        let result = unsafe { CreateMutexW(None, true, windows::core::PCWSTR(name.as_ptr())) };
        match result {
            Ok(handle) => {
                let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
                if already_exists {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    None
                } else {
                    Some(SingleInstanceGuard { handle })
                }
            }
            Err(_) => {
                // Access denied (5): the mutex exists and is owned elsewhere.
                None
            }
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
            self.handle = HANDLE(std::ptr::null_mut());
        }
    }
}

/// Keeps `c_void` import used across feature sets.
#[allow(dead_code)]
fn _unused(_: *mut c_void) {}
