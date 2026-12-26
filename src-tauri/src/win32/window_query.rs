//! Enumerates open windows (for running-app indicators and window previews)
//! and activates or closes them. Direct port of the original Win32 window
//! query: UWP apps are resolved from their `ApplicationFrameHost` frame to the
//! real app executable, taskbar filtering mirrors the Windows taskbar, and the
//! dock's own windows are excluded.

use super::util::{from_wide, is_cloaked, wide};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM, MAX_PATH};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GW_OWNER, GWL_EXSTYLE, SW_RESTORE, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub handle: isize,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningWindowInfo {
    pub handle: isize,
    pub title: String,
    pub executable_path: String,
}

/// For minimized UWP frames the child CoreWindow is reparented away, so the
/// resolved app exe is cached per frame HWND to keep labels/icons stable.
fn frame_cache() -> &'static Mutex<HashMap<isize, String>> {
    static CACHE: OnceLock<Mutex<HashMap<isize, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn own_exe_path() -> &'static str {
    static OWN: OnceLock<String> = OnceLock::new();
    OWN.get_or_init(|| {
        std::env::current_exe()
            .map(|p| normalize_path(&p.to_string_lossy()))
            .unwrap_or_default()
    })
}

fn normalize_path(path: &str) -> String {
    let trimmed = path.trim();
    let abs = match std::path::absolute(trimmed) {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => trimmed.to_string(),
    };
    abs.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(abs).trim().to_string()
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn get_process_path(hwnd: HWND) -> Option<String> {
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut size).is_ok()
    };
    let _ = unsafe { CloseHandle(process) };
    if ok && size > 0 {
        Some(normalize_path(&String::from_utf16_lossy(&buf[..size as usize])))
    } else {
        None
    }
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 1024];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        from_wide(&buf[..len as usize]).trim().to_string()
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        from_wide(&buf[..len as usize]).trim().to_string()
    }
}

fn is_progman(hwnd: HWND) -> bool {
    class_name(hwnd).eq_ignore_ascii_case("Progman")
}

fn ex_style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

// ---------------------------------------------------------------------------
// Taskbar windows (running-but-unpinned apps)
// ---------------------------------------------------------------------------

struct TaskbarCtx {
    out: Vec<RunningWindowInfo>,
}

unsafe extern "system" fn enum_taskbar_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut TaskbarCtx) };
    if let Some(info) = try_get_taskbar_window(hwnd) {
        ctx.out.push(info);
    }
    BOOL(1)
}

fn try_get_taskbar_window(hwnd: HWND) -> Option<RunningWindowInfo> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
    }
    // Skip cloaked windows (hidden by Win+D / minimized to taskbar).
    if is_cloaked(hwnd) {
        return None;
    }
    // Skip the desktop window ("Program Manager", class Progman).
    if is_progman(hwnd) {
        return None;
    }
    let ex = ex_style(hwnd);
    if ex & WS_EX_TOOLWINDOW.0 != 0 {
        return None;
    }
    // Taskbar apps: either explicitly an app window or an unowned window.
    let owner = unsafe { GetWindow(hwnd, GW_OWNER).ok() };
    let has_owner = owner.map(|h| !h.0.is_null()).unwrap_or(false);
    if ex & WS_EX_APPWINDOW.0 == 0 && has_owner {
        return None;
    }

    let title = window_title(hwnd);
    if title.is_empty() {
        return None;
    }
    let mut executable_path = get_process_path(hwnd)?;
    if executable_path.is_empty() {
        return None;
    }
    // Exclude any window owned by the dock executable itself (the settings
    // window, dialogs...).
    if !own_exe_path().is_empty() && executable_path.eq_ignore_ascii_case(own_exe_path()) {
        return None;
    }

    // UWP/AppX apps: the visible window belongs to ApplicationFrameHost, but
    // the actual app runs in a child CoreWindow. Use the child's executable.
    if file_name_of(&executable_path).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        let key = hwnd.0 as isize;
        if let Some(app_path) = child_process_exe_path(hwnd, &executable_path) {
            if let Ok(mut cache) = frame_cache().lock() {
                cache.insert(key, app_path.clone());
            }
            executable_path = app_path;
        } else if let Ok(cache) = frame_cache().lock()
            && let Some(cached) = cache.get(&key)
        {
            // Minimized frames lose their CoreWindow child.
            executable_path = cached.clone();
        }
    }

    Some(RunningWindowInfo {
        handle: hwnd.0 as isize,
        title,
        executable_path,
    })
}

struct ChildCtx {
    frame_path: String,
    result: Option<String>,
}

unsafe extern "system" fn enum_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut ChildCtx) };
    if let Some(path) = get_process_path(hwnd)
        && !path.is_empty()
        && !path.eq_ignore_ascii_case(&ctx.frame_path)
    {
        ctx.result = Some(path);
        return BOOL(0);
    }
    BOOL(1)
}

/// First child window (in z-order) running a different executable than the
/// frame host — for UWP apps that is the CoreWindow hosting the app UI.
fn child_process_exe_path(hwnd: HWND, frame_path: &str) -> Option<String> {
    let mut ctx = ChildCtx {
        frame_path: frame_path.to_string(),
        result: None,
    };
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(enum_child_proc), LPARAM(&mut ctx as *mut ChildCtx as isize));
    }
    ctx.result
}

/// Enumerates all visible top-level windows that would appear in the Windows
/// taskbar, with their owning executable path.
pub fn get_taskbar_windows() -> Vec<RunningWindowInfo> {
    // Prune cached UWP frame→app mappings for frames that no longer exist.
    if let Ok(mut cache) = frame_cache().lock() {
        cache.retain(|&handle, _| unsafe { IsWindow(Some(HWND(handle as *mut core::ffi::c_void))).as_bool() });
    }
    let mut ctx = TaskbarCtx { out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_taskbar_proc), LPARAM(&mut ctx as *mut TaskbarCtx as isize));
    }
    ctx.out
}

// ---------------------------------------------------------------------------
// Open windows of one executable (preview popup / running indicators)
// ---------------------------------------------------------------------------

struct OpenCtx<'a> {
    target_path: &'a str,
    out: Vec<WindowInfo>,
}

unsafe extern "system" fn enum_open_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut OpenCtx) };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
    }
    let title = window_title(hwnd);
    // Skip hidden/invisible windows that report visible but have empty titles.
    if title.is_empty() {
        return BOOL(1);
    }
    // Skip the desktop window ("Program Manager", class Progman).
    if is_progman(hwnd) {
        return BOOL(1);
    }
    // Skip tool windows: they never appear in the taskbar, and the dock's own
    // windows (the dock bar, preview popup, menus) are tool windows.
    if ex_style(hwnd) & WS_EX_TOOLWINDOW.0 != 0 {
        return BOOL(1);
    }
    // Skip IME helper windows belonging to the same process.
    let cls = class_name(hwnd);
    if cls.eq_ignore_ascii_case("IME") || cls.eq_ignore_ascii_case("MSCTFIME UI") {
        return BOOL(1);
    }
    if is_window_from_executable(hwnd, ctx.target_path) {
        let resolved = resolve_open_window(hwnd, &title);
        ctx.out.push(WindowInfo {
            handle: resolved,
            title,
        });
    }
    BOOL(1)
}

fn is_same_executable(process_path: &str, target_path: &str) -> bool {
    if process_path.is_empty() || target_path.is_empty() {
        return false;
    }
    if process_path.eq_ignore_ascii_case(target_path) {
        return true;
    }
    file_name_of(process_path).eq_ignore_ascii_case(&file_name_of(target_path))
}

fn is_window_from_executable(hwnd: HWND, target_path: &str) -> bool {
    match get_process_path(hwnd) {
        Some(path) => is_same_executable(&path, target_path),
        None => false,
    }
}

/// For UWP/AppX apps the visible top-level window belongs to
/// ApplicationFrameHost, while the CoreWindow matching the app's exe is
/// cloaked by the shell and cannot be shown or activated. The preview and
/// activation target is therefore resolved to the ApplicationFrameHost frame
/// that hosts the same titled window.
fn resolve_open_window(hwnd: HWND, title: &str) -> isize {
    let frame = find_frame_with_title(title);
    if frame != 0 { frame } else { hwnd.0 as isize }
}

struct FrameCtx<'a> {
    title: &'a str,
    result: isize,
}

unsafe extern "system" fn enum_frame_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut FrameCtx) };
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || is_cloaked(hwnd) {
            return BOOL(1);
        }
    }
    if ex_style(hwnd) & WS_EX_TOOLWINDOW.0 != 0 {
        return BOOL(1);
    }
    let Some(path) = get_process_path(hwnd) else {
        return BOOL(1);
    };
    if !file_name_of(&path).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        return BOOL(1);
    }
    if window_title(hwnd).eq_ignore_ascii_case(ctx.title) {
        ctx.result = hwnd.0 as isize;
        return BOOL(0);
    }
    BOOL(1)
}

fn find_frame_with_title(title: &str) -> isize {
    if title.is_empty() {
        return 0;
    }
    let mut ctx = FrameCtx { title, result: 0 };
    unsafe {
        let _ = EnumWindows(Some(enum_frame_proc), LPARAM(&mut ctx as *mut FrameCtx as isize));
    }
    ctx.result
}

/// All visible top-level windows whose owning process image path matches
/// `executable_path` (full path, or filename fallback).
pub fn get_open_windows(executable_path: &str) -> Vec<WindowInfo> {
    if executable_path.is_empty() {
        return Vec::new();
    }
    let target = normalize_path(executable_path);
    let mut ctx = OpenCtx {
        target_path: &target,
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_open_proc), LPARAM(&mut ctx as *mut OpenCtx as isize));
    }
    ctx.out
}

/// Restores the window if minimized and brings it to the foreground.
pub fn activate_window(handle: isize) {
    if handle == 0 {
        return;
    }
    let hwnd = HWND(handle as *mut core::ffi::c_void);
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Asks the window to close by posting WM_CLOSE (like the taskbar).
pub fn close_window(handle: isize) {
    if handle == 0 {
        return;
    }
    let hwnd = HWND(handle as *mut core::ffi::c_void);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Keeps `wide` and `MAX_PATH` referenced for documentation parity with the
/// original interop layer.
#[allow(dead_code)]
fn _unused() {
    let _ = MAX_PATH;
    let _ = wide("");
}
