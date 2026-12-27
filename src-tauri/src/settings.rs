//! Settings window backend.
//!
//! The settings window runs in its own short-lived process (`--settings`):
//! the dock process spawns it on demand and it exits when the window closes,
//! so the always-resident dock never loads WebView2 and all WebView2 memory
//! is reclaimed when Settings is closed. The settings process owns an
//! `AppCore` loaded from `%APPDATA%\CedroModernDock\config.json`, persists
//! every change immediately, posts `WM_APP_REFRESH` to the dock window, and
//! reloads its state when the dock reports changes made from its menus.

use crate::core::{AppCore, ThemeDeleteOutcome};
use crate::dock::messages::{WM_APP_REFRESH, WM_APP_SETTINGS_CLOSED, WM_APP_WAKE};
use crate::model::*;
use crate::render::assets;
use crate::theme::ThemeColor;
use crate::theme_render::{self, DockSurface, SurfaceBackground};
use crate::win32::{icons as winextract, launcher, system as winsystem};
use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EnumChildWindows, EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_WNDPROC, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, WNDPROC,
};

pub const PAGE_ITEMS: usize = 0;
pub const PAGE_ICONS: usize = 1;
pub const PAGE_APPEARANCE: usize = 2;
pub const PAGE_THEMES: usize = 3;
pub const PAGE_POSITION: usize = 4;
pub const PAGE_GENERAL: usize = 5;

/// Cross-process messages posted to the settings window.
pub const WM_SETTINGS_NAVIGATE: u32 = 0x8000 + 50;
pub const WM_SETTINGS_RELOAD: u32 = 0x8000 + 51;

pub struct AppState {
    pub core: Arc<Mutex<AppCore>>,
    /// Coordinator window of the dock process (or the dock window in settings mode).
    pub dock_hwnd: AtomicIsize,
    /// Dock selected in the settings window (0 = fall back to the first dock).
    pub selected_dock_id: AtomicU32,
}

impl AppState {
    /// Tells the dock process to reload config.json and rebuild itself.
    pub fn refresh_dock(&self, wake: bool) {
        let hwnd = self.dock_hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let dock = HWND(hwnd as *mut std::ffi::c_void);
                let _ = PostMessageW(Some(dock), WM_APP_REFRESH, WPARAM(0), LPARAM(1));
                if wake {
                    let _ = PostMessageW(Some(dock), WM_APP_WAKE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    /// Dock id currently targeted by settings commands (falls back to the
    /// first configured dock when the stored id disappeared).
    pub fn current_dock_id(&self) -> u32 {
        let core = match self.core.lock() {
            Ok(core) => core,
            Err(_) => return 1,
        };
        let wanted = self.selected_dock_id.load(Ordering::SeqCst);
        if wanted != 0 && core.dock(wanted).is_some() {
            wanted
        } else {
            core.default_dock_id()
        }
    }

    pub fn snapshot(&self) -> Value {
        let dock_id = self.current_dock_id();
        build_state(&self.core, Some(dock_id))
    }
}

static SETTINGS_CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);
static SETTINGS_APP: OnceLock<AppHandle> = OnceLock::new();
static SETTINGS_OLD_PROC: AtomicIsize = AtomicIsize::new(0);

/// True while the settings process is running (reaps the child if it exited).
pub fn is_open(_app: &AppHandle) -> bool {
    if let Ok(mut guard) = SETTINGS_CHILD.lock() {
        if let Some(child) = guard.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) => {
                    *guard = None;
                    false
                }
                Ok(None) => true,
                Err(_) => {
                    *guard = None;
                    false
                }
            }
        } else {
            false
        }
    } else {
        false
    }
}

fn wake_dock(app: &AppHandle) {
    let state = app.state::<AppState>();
    let hwnd = state.dock_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut std::ffi::c_void)), WM_APP_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

struct FindCtx {
    pid: u32,
    found: isize,
}

unsafe extern "system" fn find_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut FindCtx) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == ctx.pid && unsafe { IsWindowVisible(hwnd).as_bool() } {
        ctx.found = hwnd.0 as isize;
        return BOOL(0);
    }
    BOOL(1)
}

fn find_settings_window() -> isize {
    let pid = match SETTINGS_CHILD.lock() {
        Ok(guard) => guard.as_ref().map(|c| c.id()),
        Err(_) => None,
    };
    let Some(pid) = pid else { return 0 };
    let mut ctx = FindCtx { pid, found: 0 };
    unsafe {
        let _ = EnumWindows(Some(find_window_proc), LPARAM(&mut ctx as *mut FindCtx as isize));
    }
    ctx.found
}

/// Terminates the settings process (called when the dock exits).
pub fn close_settings_process() {
    if let Ok(mut guard) = SETTINGS_CHILD.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Opens the Settings window in its own process (or focuses/navigates the
/// existing one). Called from the dock process; `dock_id` optionally selects
/// which dock's settings to show.
pub fn open_settings(app: &AppHandle, page: Option<usize>, dock_id: Option<u32>) {
    wake_dock(app);
    if is_open(app) {
        let hwnd = find_settings_window();
        if hwnd != 0 {
            unsafe {
                let h = HWND(hwnd as *mut std::ffi::c_void);
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
                if page.is_some() || dock_id.is_some() {
                    let page_arg = page.map(|p| p as usize).unwrap_or(usize::MAX);
                    let dock_arg = dock_id.unwrap_or(0) as isize;
                    let _ = PostMessageW(Some(h), WM_SETTINGS_NAVIGATE, WPARAM(page_arg), LPARAM(dock_arg));
                }
            }
            return;
        }
    }
    let dock_hwnd = app.state::<AppState>().dock_hwnd.load(Ordering::SeqCst);
    let Ok(exe) = std::env::current_exe() else { return };
    let page_arg: i64 = page.map(|p| p as i64).unwrap_or(-1);
    let dock_arg: u32 = dock_id.unwrap_or(0);
    match Command::new(exe)
        .args(["--settings", &page_arg.to_string(), &dock_hwnd.to_string(), &dock_arg.to_string()])
        .spawn()
    {
        Ok(child) => {
            if let Ok(mut guard) = SETTINGS_CHILD.lock() {
                *guard = Some(child);
            }
        }
        Err(e) => eprintln!("Failed to start the settings process: {e}"),
    }
}

/// Notifies the open settings process that the dock changed something from
/// its context menus: it reloads its core from disk and refreshes its UI.
pub fn notify_state_changed(_app: &AppHandle, _core: &Arc<Mutex<AppCore>>) {
    let hwnd = find_settings_window();
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut std::ffi::c_void)), WM_SETTINGS_RELOAD, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn settings_window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_SETTINGS_NAVIGATE {
        if let Some(app) = SETTINGS_APP.get() {
            let state = app.state::<AppState>();
            if lparam.0 > 0 {
                let dock_id = lparam.0 as u32;
                let exists = state.core.lock().map(|core| core.dock(dock_id).is_some()).unwrap_or(false);
                if exists {
                    state.selected_dock_id.store(dock_id, Ordering::SeqCst);
                    let _ = app.emit("state-changed", state.snapshot());
                }
            }
            let page = wparam.0;
            if page != usize::MAX {
                let _ = app.emit("navigate", page);
            }
        }
        return LRESULT(0);
    }
    if msg == WM_SETTINGS_RELOAD {
        if let Some(app) = SETTINGS_APP.get() {
            let state = app.state::<AppState>();
            {
                let mut core = state.core.lock().unwrap();
                core.reload_from_disk();
            }
            let snapshot = state.snapshot();
            let _ = app.emit("state-changed", snapshot);
        }
        return LRESULT(0);
    }
    let old = SETTINGS_OLD_PROC.load(Ordering::SeqCst);
    if old != 0 {
        let prev: WNDPROC = unsafe { std::mem::transmute(old) };
        return unsafe { CallWindowProcW(prev, hwnd, msg, wparam, lparam) };
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn apply_dark_titlebar(raw_hwnd: isize) {
    let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
    unsafe {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const i32 as *const std::ffi::c_void, 4);
        let caption: u32 = 0x001F1B1B; // COLORREF 0x00BBGGRR -> #1B1B1F
        let text: u32 = 0x00F5F2F2;
        let border: u32 = 0x00362F2F;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(35), &caption as *const u32 as *const std::ffi::c_void, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(36), &text as *const u32 as *const std::ffi::c_void, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(34), &border as *const u32 as *const std::ffi::c_void, 4);
        // Nudge the non-client frame so the new colors are painted immediately.
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Creates the settings window (settings process only).
pub fn create_settings_window(app: &AppHandle, page: Option<usize>) {
    let title = {
        let state = app.state::<AppState>();
        let core = state.core.lock().unwrap();
        core.loc.text("settings.window.title")
    };
    let app_for_event = app.clone();
    let builder = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(1000.0, 700.0)
        .min_inner_size(860.0, 560.0)
        .center()
        .resizable(true)
        .decorations(true)
        .theme(Some(tauri::Theme::Dark))
        .background_color(tauri::window::Color(0x1B, 0x1B, 0x1F, 0xFF));
    match builder.build() {
        Ok(win) => {
            let _ = SETTINGS_APP.set(app.clone());
            if let Ok(h) = win.hwnd() {
                let raw = h.0 as isize;
                apply_dark_titlebar(raw);
                // Subclass to receive cross-process navigate/reload messages.
                unsafe {
                    let hwnd = HWND(raw as *mut std::ffi::c_void);
                    let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, settings_window_proc as *const () as usize as isize);
                    SETTINGS_OLD_PROC.store(old, Ordering::SeqCst);
                }
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    apply_dark_titlebar(raw);
                });
            }
            win.on_window_event(move |event| {
                if let tauri::WindowEvent::Destroyed = event {
                    let state = app_for_event.state::<AppState>();
                    let hwnd = state.dock_hwnd.load(Ordering::SeqCst);
                    if hwnd != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(hwnd as *mut std::ffi::c_void)), WM_APP_SETTINGS_CLOSED, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            });
            if let Some(p) = page {
                let win2 = win.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(450));
                    let _ = win2.emit("navigate", p);
                });
            }
        }
        Err(e) => eprintln!("Failed to open settings window: {e}"),
    }
}

// ---------------------------------------------------------------------------
// Snapshot building
// ---------------------------------------------------------------------------

fn css_rgba(a: u8, r: u8, g: u8, b: u8) -> String {
    format!("rgba({r}, {g}, {b}, {:.4})", a as f64 / 255.0)
}

fn css_color(c: ThemeColor, extra_alpha: f64) -> String {
    let a = (c.a as f64 / 255.0 * extra_alpha).clamp(0.0, 1.0);
    format!("rgba({}, {}, {}, {:.4})", c.r, c.g, c.b, a)
}

fn hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn parse_hex_rgb(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some([r, g, b])
}

fn surface_css(surface: &DockSurface) -> (String, String, f64) {
    // Returns (background_css, box_shadow_css, border_radius_px) for the miniature preview.
    let opacity = surface.opacity;
    let stops_css = |stops: &[ThemeColor]| -> String {
        let n = stops.len();
        stops
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{} {:.1}%", css_color(*c, opacity), i as f64 / (n as f64 - 1.0) * 100.0))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let background = match &surface.background {
        SurfaceBackground::Solid(c) => css_color(*c, opacity),
        SurfaceBackground::Gradient { stops, angle_deg } => {
            let css_angle = 90.0 + angle_deg;
            format!("linear-gradient({css_angle:.2}deg, {})", stops_css(stops))
        }
    };
    let shadow = match &surface.shadow {
        Some(s) => {
            let k = 0.45;
            format!(
                "0px {:.2}px {:.2}px {:.2}px {}",
                s.offset_y * k,
                s.blur * k,
                s.spread * k,
                css_rgba(s.color.a, s.color.r, s.color.g, s.color.b)
            )
        }
        None => "none".to_string(),
    };
    let radius = (surface.corner_radius as f64 * 0.45 + if surface.corner_radius > 0 { 1.0 } else { 0.0 }).round();
    (background, shadow, radius)
}

fn icon_data_url_for_item(_core: &AppCore, item: &DockItem, recycle_bin_empty: bool) -> Option<String> {
    let from_file = |path: &Path| -> Option<String> { assets::data_url_from_file(path, 32) };
    let from_asset = |name: &str| -> Option<String> { assets::data_url_from_asset(name, 32) };
    match item {
        DockItem::Settings(s) => {
            let name = assets::resource_file_name(&s.path);
            from_asset(&name).or_else(|| from_asset("folder.png"))
        }
        DockItem::Separator(_) => from_asset("open-softwares-separator-1.png"),
        DockItem::WindowsModule(m) => {
            let file = match m.module.as_str() {
                "start" => "start_menu.png",
                "mypc" => "my_computer.png",
                "trash" => {
                    if recycle_bin_empty {
                        "trash_empty.png"
                    } else {
                        "trash.png"
                    }
                }
                "ctrlpnl" => "control.png",
                "pconfig" => "windows_settings.png",
                _ => "",
            };
            if !file.is_empty() {
                from_asset(file)
            } else {
                from_asset("folder.png")
            }
        }
        DockItem::Program(p) => {
            let cached = winextract::cached_program_icon_path(p.executable_path());
            if cached.is_file() { from_file(&cached) } else { None }
        }
        DockItem::Folder(f) => {
            let cached = winextract::cached_folder_icon_path(f.folder_path());
            if cached.is_file() { from_file(&cached) } else { from_asset("folder.png") }
        }
    }
    .or_else(|| from_asset("folder.png"))
}

/// Builds the full settings state snapshot for the selected dock (localized
/// strings, items, theme gallery previews, appearance, positioning and general
/// flags), plus the list of docks and the selected dock id.
pub fn build_state(core: &Arc<Mutex<AppCore>>, selected_dock_id: Option<u32>) -> Value {
    let core = core.lock().unwrap();
    let selected_model = core.dock_or_first(selected_dock_id).cloned().unwrap_or_default();
    let model = &selected_model;
    let selected_id = model.id;
    let loc = &core.loc;

    let docks: Vec<Value> = core
        .config
        .docks
        .iter()
        .enumerate()
        .map(|(i, d)| json!({ "id": d.id, "number": i + 1 }))
        .collect();

    let strings: serde_json::Map<String, Value> = loc.bundle().iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
    let languages: Vec<Value> = SupportedLanguage::ALL
        .iter()
        .map(|l| json!({ "name": l.name(), "native": l.native_name() }))
        .collect();

    let recycle_bin_empty = model
        .items
        .iter()
        .any(|it| matches!(it, DockItem::WindowsModule(m) if m.module == "trash"))
        && launcher::recycle_bin_is_empty_cached(std::time::Duration::from_secs(5));
    let mut items = Vec::new();
    let loc_items: Vec<&DockItem> = model.items.iter().collect();
    for (i, item) in loc_items.iter().enumerate() {
        let label = loc.dock_item_label(item);
        let (detail, kind) = match item {
            DockItem::Program(p) => (Value::String(p.executable_path().to_string()), "program"),
            DockItem::Folder(f) => (Value::String(f.folder_path().to_string()), "folder"),
            DockItem::Separator(_) => (Value::String(loc.text_or("settings.items.kind.separator", "Separator")), "separator"),
            DockItem::WindowsModule(_) => (Value::String(loc.text_or("settings.items.kind.module", "Windows module")), "module"),
            DockItem::Settings(_) => (Value::String(loc.text_or("settings.items.kind.settings", "Cedro settings")), "settings"),
        };
        let icon = icon_data_url_for_item(&core, item, recycle_bin_empty);
        items.push(json!({
            "index": i,
            "label": label,
            "detail": detail,
            "kind": kind,
            "icon": icon,
            "canRemove": !item.is_settings(),
            "hidden": item.is_settings() && model.hide_settings_item,
        }));
    }

    // Theme gallery.
    let active = core.active_theme();
    let built_in_label = loc.text_or("settings.themes.builtIn", "Built-in");
    let mut themes = Vec::new();
    for theme in core.themes.themes() {
        let surface = theme_render::build_surface(theme, model);
        let (background, shadow, radius) = surface_css(&surface);
        let m = &theme.manifest;
        let parts = {
            let mut p: Vec<String> = Vec::new();
            if let Some(a) = &m.author
                && !a.trim().is_empty()
            {
                p.push(a.clone());
            }
            if let Some(v) = &m.version
                && !v.trim().is_empty()
            {
                p.push(format!("v{v}"));
            }
            if theme.is_built_in {
                p.push(built_in_label.clone());
            }
            p.join(" · ")
        };
        let description = m.description.as_ref().filter(|d| !d.trim().is_empty()).cloned();
        let warnings = if theme.warnings.is_empty() { None } else { Some(theme.warnings.join("\n")) };
        let ind = m.indicator.as_ref();
        let ind_style = ind.and_then(|i| i.style.clone()).unwrap_or_else(|| "dot".to_string());
        let ind_size = (ind.and_then(|i| i.size).unwrap_or(4.0) * 0.75).max(2.5);
        let ind_color = ind.and_then(|i| i.color.as_deref()).and_then(ThemeColor::try_parse).unwrap_or_else(ThemeColor::white);
        let has_indicator = ind_style != "none";
        let (ind_w, ind_h) = match ind_style.as_str() {
            "line" => (10.0, (2.0f64).max(ind_size * 0.6)),
            "pill" => (ind_size * 3.0, ind_size),
            _ => (ind_size, ind_size),
        };
        themes.push(json!({
            "id": theme.id(),
            "name": theme.name(),
            "description": description,
            "byline": parts,
            "isBuiltIn": theme.is_built_in,
            "warnings": warnings,
            "isActive": theme.id().eq_ignore_ascii_case(active.id()),
            "preview": {
                "background": background,
                "borderColor": surface.border_color.map(|c| css_rgba(c.a, c.r, c.g, c.b)),
                "borderThickness": surface.border_thickness.min(2.0),
                "cornerRadius": radius,
                "shadow": shadow,
                "highlight": surface.highlight.map(|c| css_rgba(c.a, c.r, c.g, c.b)),
                "indicatorColor": css_rgba(ind_color.a, ind_color.r, ind_color.g, ind_color.b),
                "indicatorWidth": ind_w,
                "indicatorHeight": ind_h,
                "indicatorRadius": ind_w.min(ind_h) / 2.0,
                "hasIndicator": has_indicator,
                "accent": css_rgba(surface.accent.a, surface.accent.r, surface.accent.g, surface.accent.b),
            }
        }));
    }

    let active_dock = active.manifest.dock.as_ref();
    let owns_color = active_dock.map(|d| d.background.is_some() || d.gradient.is_some()).unwrap_or(false);
    let can_edit_dock_color = !owns_color;
    let can_edit_transparency = !(owns_color || active_dock.and_then(|d| d.opacity).is_some());
    let can_edit_rounding = active_dock.and_then(|d| d.corner_radius).is_none();
    let can_edit_padding = active_dock.and_then(|d| d.padding).is_none();
    let mut imposed: Vec<String> = Vec::new();
    if !can_edit_dock_color {
        imposed.push(loc.text_or("settings.themes.override.color", "background color"));
    }
    if !can_edit_transparency {
        imposed.push(loc.text_or("settings.themes.override.transparency", "transparency"));
    }
    if !can_edit_rounding {
        imposed.push(loc.text_or("settings.themes.override.rounding", "rounding"));
    }
    if !can_edit_padding {
        imposed.push(loc.text_or("settings.themes.override.padding", "inner margin"));
    }
    let override_notice = if imposed.is_empty() {
        None
    } else {
        let pattern = loc.text_or(
            "settings.themes.override.notice",
            "The \"{0}\" theme sets: {1}. Choose the Cedro theme to customize everything.",
        );
        Some(crate::localization::format_message(&pattern, &[active.name().to_string(), imposed.join(", ")]))
    };

    let dock_rgb = assets::parse_rgb(&model.dock_color_rgb);
    let tint_rgb = assets::parse_rgb(&model.tint_color_rgb);
    let language_index = SupportedLanguage::ALL
        .iter()
        .position(|l| *l == core.config.language)
        .unwrap_or(0);

    let monitors = crate::win32::util::list_monitors();
    let monitor_list: Vec<Value> = monitors
        .iter()
        .map(|m| {
            json!({
                "id": m.device_name,
                "number": m.number,
                "isPrimary": m.is_primary,
                "width": m.monitor_area.width.round() as i64,
                "height": m.monitor_area.height.round() as i64,
            })
        })
        .collect();
    let selected_monitor = model
        .static_monitor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|want| monitors.iter().find(|m| m.device_name.eq_ignore_ascii_case(want)))
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
        .map(|m| m.device_name.clone())
        .unwrap_or_default();

    json!({
        "strings": strings,
        "languages": languages,
        "languageIndex": language_index,
        "docks": docks,
        "selectedDockId": selected_id,
        "canRemoveDock": core.config.docks.len() > 1,
        "items": items,
        "iconSize": model.icons_size,
        "iconSpacing": model.spacing_between_icons,
        "transparency": core.dock_transparency_percentage(selected_id),
        "borderRounding": model.dock_border_rounding,
        "dockPadding": core.dock_padding(selected_id),
        "dockColor": { "hex": hex_color(dock_rgb), "rgb": dock_rgb },
        "tintIcons": model.tint_icons,
        "tintColor": { "hex": hex_color(tint_rgb), "rgb": tint_rgb },
        "isStaticMode": model.positioning_mode == PositioningMode::Static,
        "verticalAnchor": model.vertical_anchor.as_i32(),
        "horizontalAnchor": model.horizontal_anchor.as_i32(),
        "topSpacing": model.top_spacing,
        "leftSpacing": model.left_spacing,
        "rightSpacing": model.right_spacing,
        "bottomSpacing": model.bottom_spacing,
        "monitors": monitor_list,
        "staticMonitor": selected_monitor,
        "isAutoStartEnabled": winsystem::is_auto_start_enabled(),
        "showUnpinnedRunningApps": model.show_unpinned_running_apps,
        "isVerticalDock": model.vertical_dock,
        "iconsLocked": model.icons_locked,
        "isDiscreetMode": model.discreet_mode,
        "discreetModeDelay": core.discreet_mode_delay(selected_id),
        "discreetModeOpacity": core.discreet_mode_opacity(selected_id),
        "hideSettingsItem": model.hide_settings_item,
        "themeId": active.id(),
        "activeThemeName": active.name(),
        "themesFolder": core.themes.themes_directory().to_string_lossy(),
        "themes": themes,
        "themeErrors": if core.themes.load_errors.is_empty() { None } else { Some(core.themes.load_errors.join("\n")) },
        "themeOverrideNotice": override_notice,
        "canEditDockColor": can_edit_dock_color,
        "canEditTransparency": can_edit_transparency,
        "canEditRounding": can_edit_rounding,
        "canEditPadding": can_edit_padding,
    })
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

type CmdResult = Result<Value, String>;

fn apply_and_return(app: &AppHandle) -> CmdResult {
    let state = app.state::<AppState>();
    state.refresh_dock(true);
    Ok(state.snapshot())
}

fn rfd_bytes_placeholder() -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"");
    v
}

#[tauri::command]
pub fn settings_get_state(app: AppHandle) -> Value {
    let state = app.state::<AppState>();
    state.snapshot()
}

#[tauri::command]
pub fn settings_wake(app: AppHandle) {
    wake_dock(&app);
}

#[tauri::command]
pub fn settings_select_dock(app: AppHandle, dock_id: u32) -> CmdResult {
    let state = app.state::<AppState>();
    let exists = state.core.lock().map(|core| core.dock(dock_id).is_some()).unwrap_or(false);
    if exists {
        state.selected_dock_id.store(dock_id, Ordering::SeqCst);
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn settings_add_dock(app: AppHandle) -> CmdResult {
    let state = app.state::<AppState>();
    let new_id = {
        let mut core = state.core.lock().map_err(|_| "state lock poisoned".to_string())?;
        core.add_dock()
    };
    state.selected_dock_id.store(new_id, Ordering::SeqCst);
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_remove_dock(app: AppHandle, dock_id: u32) -> CmdResult {
    let state = app.state::<AppState>();
    let removed = {
        let mut core = state.core.lock().map_err(|_| "state lock poisoned".to_string())?;
        core.remove_dock(dock_id)
    };
    if removed {
        let selected = state.selected_dock_id.load(Ordering::SeqCst);
        let needs_reselect = selected == dock_id
            || state.core.lock().map(|core| core.dock(selected).is_none()).unwrap_or(true);
        if needs_reselect {
            let fallback = state.core.lock().map(|core| core.default_dock_id()).unwrap_or(1);
            state.selected_dock_id.store(fallback, Ordering::SeqCst);
        }
        state.refresh_dock(true);
    }
    Ok(state.snapshot())
}

/// Applies a simple appearance/positioning/general field change to the selected dock.
#[tauri::command]
pub fn settings_update(app: AppHandle, field: String, value: Value) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().map_err(|_| "state lock poisoned".to_string())?;
        let dock_id = {
            let wanted = state.selected_dock_id.load(Ordering::SeqCst);
            if wanted != 0 && core.dock(wanted).is_some() {
                wanted
            } else {
                core.default_dock_id()
            }
        };
        let current = core.dock_or_first(Some(dock_id)).cloned().unwrap_or_default();
        match field.as_str() {
            "iconSize" => {
                let v = value.as_i64().unwrap_or(current.icons_size as i64) as i32;
                core.set_icons_size(dock_id, v);
            }
            "iconSpacing" => {
                let v = value.as_i64().unwrap_or(current.spacing_between_icons as i64) as i32;
                core.set_spacing_between_icons(dock_id, v);
            }
            "transparency" => core.set_dock_transparency_percentage(dock_id, value.as_i64().unwrap_or(30) as i32),
            "borderRounding" => core.set_dock_border_rounding(dock_id, value.as_i64().unwrap_or(10) as i32),
            "dockPadding" => core.set_dock_padding(dock_id, value.as_i64().unwrap_or(10) as i32),
            "dockColor" => {
                let rgb = parse_hex_rgb(value.as_str().unwrap_or("")).or_else(|| {
                    let r = value.get("r")?.as_u64()? as u8;
                    let g = value.get("g")?.as_u64()? as u8;
                    let b = value.get("b")?.as_u64()? as u8;
                    Some([r, g, b])
                });
                if let Some(rgb) = rgb {
                    core.set_dock_color_rgb(dock_id, assets::format_rgb(rgb));
                }
            }
            "tintIcons" => core.set_tint_icons(dock_id, value.as_bool().unwrap_or(false)),
            "tintColor" => {
                let rgb = parse_hex_rgb(value.as_str().unwrap_or("")).or_else(|| {
                    let r = value.get("r")?.as_u64()? as u8;
                    let g = value.get("g")?.as_u64()? as u8;
                    let b = value.get("b")?.as_u64()? as u8;
                    Some([r, g, b])
                });
                if let Some(rgb) = rgb {
                    core.set_tint_color_rgb(dock_id, assets::format_rgb(rgb));
                }
            }
            "showUnpinnedRunningApps" => core.set_show_unpinned_running_apps(dock_id, value.as_bool().unwrap_or(true)),
            "isVerticalDock" => core.set_vertical_dock(dock_id, value.as_bool().unwrap_or(false)),
            "iconsLocked" => core.set_icons_locked(dock_id, value.as_bool().unwrap_or(true)),
            "isDiscreetMode" => core.set_discreet_mode(dock_id, value.as_bool().unwrap_or(false)),
            "discreetModeDelay" => core.set_discreet_mode_delay(dock_id, value.as_i64().unwrap_or(300) as i32),
            "discreetModeOpacity" => core.set_discreet_mode_opacity(dock_id, value.as_i64().unwrap_or(15) as i32),
            "hideSettingsItem" => core.set_hide_settings_item(dock_id, value.as_bool().unwrap_or(false)),
            "isAutoStartEnabled" => {
                if value.as_bool().unwrap_or(false) {
                    winsystem::enable_auto_start();
                } else {
                    winsystem::disable_auto_start();
                }
            }
            "isStaticMode" => {
                let static_mode = value.as_bool().unwrap_or(true);
                let mode = if static_mode { PositioningMode::Static } else { PositioningMode::Dynamic };
                if current.positioning_mode == PositioningMode::Static && mode == PositioningMode::Dynamic {
                    // Switching to dynamic seeds the position with the bar's current screen position.
                    let pos = current_bar_position(&app, dock_id);
                    if let Some((x, y)) = pos {
                        core.set_dock_position(dock_id, x, y);
                    }
                }
                core.set_positioning_mode(dock_id, mode);
            }
            "verticalAnchor" => core.set_vertical_anchor(dock_id, VerticalAnchor::from_i64(value.as_i64().unwrap_or(0))),
            "horizontalAnchor" => core.set_horizontal_anchor(dock_id, HorizontalAnchor::from_i64(value.as_i64().unwrap_or(1))),
            "topSpacing" => core.set_top_spacing(dock_id, value.as_i64().unwrap_or(20) as i32),
            "leftSpacing" => core.set_left_spacing(dock_id, value.as_i64().unwrap_or(20) as i32),
            "rightSpacing" => core.set_right_spacing(dock_id, value.as_i64().unwrap_or(20) as i32),
            "bottomSpacing" => core.set_bottom_spacing(dock_id, value.as_i64().unwrap_or(20) as i32),
            "staticMonitor" => {
                let name = value
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                core.set_static_monitor(dock_id, name);
            }
            _ => return Err(format!("unknown field '{field}'")),
        }
    }
    state.refresh_dock(true);
    Ok(())
}

struct FindDockCtx {
    dock_id: u32,
    found: isize,
}

fn dock_window_matches(hwnd: HWND, dock_id: u32) -> bool {
    let mut buf = [0u16; 64];
    let len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut buf) };
    let class = if len > 0 {
        crate::win32::util::from_wide(&buf[..len as usize])
    } else {
        String::new()
    };
    if class != crate::dock::DOCK_CLASS {
        return false;
    }
    let name = wide_str("CedroDockId");
    let prop = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, windows::core::PCWSTR(name.as_ptr()))
    };
    !prop.0.is_null() && prop.0 as usize as u32 == dock_id
}

unsafe extern "system" fn find_dock_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut FindDockCtx) };
    if dock_window_matches(hwnd, ctx.dock_id) {
        ctx.found = hwnd.0 as isize;
        return BOOL(0);
    }
    BOOL(1)
}

unsafe extern "system" fn find_dock_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = lparam.0 as *mut FindDockCtx;
    if unsafe { (*ctx).found } != 0 {
        return BOOL(0);
    }
    if dock_window_matches(hwnd, unsafe { (*ctx).dock_id }) {
        unsafe { (*ctx).found = hwnd.0 as isize };
        return BOOL(0);
    }
    // Dock windows are WS_CHILD of the desktop's SHELLDLL_DefView, so they are
    // not top-level windows; enumerate descendants of every top-level window.
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(find_dock_child_proc), lparam);
        if (*ctx).found != 0 { BOOL(0) } else { BOOL(1) }
    }
}

/// Finds the dock window belonging to `dock_id` via its window property.
fn find_dock_window(dock_id: u32) -> isize {
    let mut ctx = FindDockCtx { dock_id, found: 0 };
    unsafe {
        let _ = EnumWindows(Some(find_dock_proc), LPARAM(&mut ctx as *mut FindDockCtx as isize));
    }
    ctx.found
}

/// Current visible bar position on screen (physical pixels), queried from the
/// dock window belonging to `dock_id`.
fn current_bar_position(_app: &AppHandle, dock_id: u32) -> Option<(f64, f64)> {
    let hwnd = find_dock_window(dock_id);
    if hwnd == 0 {
        return None;
    }
    let h = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
    let mut rect = windows::Win32::Foundation::RECT::default();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut rect).ok()?;
    }
    // The visible bar is inset from the window by the headroom stored by the dock.
    let bar_x = rect.left as f64 + dock_headroom_px(h);
    let bar_y = rect.top as f64 + dock_headroom_px(h);
    Some((bar_x, bar_y))
}

fn dock_headroom_px(hwnd: windows::Win32::Foundation::HWND) -> f64 {
    // Kept in sync by the dock via a window property when layouts change.
    unsafe {
        let value = windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, windows::core::PCWSTR(wide_str("CedroDockHeadroom").as_ptr()));
        if !value.0.is_null() {
            return value.0 as usize as f64;
        }
    }
    0.0
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn active_dock_id(state: &AppState, core: &AppCore) -> u32 {
    let wanted = state.selected_dock_id.load(Ordering::SeqCst);
    if wanted != 0 && core.dock(wanted).is_some() {
        wanted
    } else {
        core.default_dock_id()
    }
}

#[tauri::command]
pub fn settings_add_program(app: AppHandle) -> CmdResult {
    let picked = rfd::FileDialog::new().add_filter("Executable", &["exe"]).pick_file();
    if let Some(file) = picked {
        let sel = crate::program_resolver::resolve(&file.to_string_lossy());
        let state = app.state::<AppState>();
        {
            let mut core = state.core.lock().unwrap();
            let dock_id = active_dock_id(&state, &core);
            core.add_item(dock_id, DockItem::Program(ProgramItem::new(sel.label, sel.executable_path)));
        }
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_add_folder(app: AppHandle) -> CmdResult {
    let picked = rfd::FileDialog::new().pick_folder();
    if let Some(folder) = picked {
        let path = folder.to_string_lossy().to_string();
        let label = {
            let trimmed = path.trim_end_matches(['\\', '/']);
            let l = Path::new(trimmed).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if l.trim().is_empty() { path.clone() } else { l }
        };
        let state = app.state::<AppState>();
        {
            let mut core = state.core.lock().unwrap();
            let dock_id = active_dock_id(&state, &core);
            core.add_item(dock_id, DockItem::Folder(FolderItem::new(label, path)));
        }
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_add_module(app: AppHandle, module: String) -> CmdResult {
    let label = match module.as_str() {
        "start" => "Start Menu".to_string(),
        "mypc" => "My Computer".to_string(),
        "trash" => "Recycle Bin".to_string(),
        "ctrlpnl" => "Control Panel".to_string(),
        "pconfig" => "Settings".to_string(),
        _ => module.clone(),
    };
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        core.add_item(dock_id, DockItem::WindowsModule(WindowsModuleItem::new(label, module)));
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_add_separator(app: AppHandle, after_index: Option<i64>) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        match after_index {
            Some(i) if i >= 0 => core.insert_item(dock_id, i as usize + 1, DockItem::Separator(Default::default())),
            _ => core.add_item(dock_id, DockItem::Separator(Default::default())),
        }
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_remove_item(app: AppHandle, index: i64) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        core.remove_item(dock_id, index.max(0) as usize);
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_move_item_up(app: AppHandle, index: i64) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        let len = core.dock(dock_id).map(|d| d.items.len()).unwrap_or(0);
        let i = index.max(0) as usize;
        if i > 0 && i < len {
            core.swap_items(dock_id, i, i - 1);
        }
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_move_item_down(app: AppHandle, index: i64) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        let len = core.dock(dock_id).map(|d| d.items.len()).unwrap_or(0);
        let i = index.max(0) as usize;
        if i + 1 < len {
            core.swap_items(dock_id, i, i + 1);
        }
    }
    apply_and_return(&app)
}

/// Drag-reorder: removes the row at `from_index` and inserts it into the gap
/// at `to_gap_index` (0..=count) — DockModel.MoveItem gap semantics.
#[tauri::command]
pub fn settings_move_item(app: AppHandle, from_index: i64, to_gap_index: i64) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        let len = core.dock(dock_id).map(|d| d.items.len()).unwrap_or(0);
        let from = from_index.max(0) as usize;
        let to = to_gap_index.max(0) as usize;
        if from < len {
            core.move_item_gap(dock_id, from, to);
        }
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_set_language(app: AppHandle, language_index: i64) -> CmdResult {
    let state = app.state::<AppState>();
    {
        let mut core = state.core.lock().unwrap();
        let lang = SupportedLanguage::from_i64(language_index);
        core.set_language(lang);
    }
    apply_and_return(&app)
}

// ---------------------------------------------------------------------------
// Themes
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_apply_theme(app: AppHandle, id: String) -> CmdResult {
    {
        let state = app.state::<AppState>();
        let mut core = state.core.lock().unwrap();
        core.set_active_theme(&id);
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_import_theme(app: AppHandle) -> CmdResult {
    let picked = rfd::FileDialog::new()
        .add_filter("Cedro theme", &["cedrotheme", "zip"])
        .add_filter("theme.json", &["json"])
        .pick_file();
    let Some(path) = picked else {
        return apply_and_return(&app);
    };
    let state = app.state::<AppState>();
    let result = {
        let mut core = state.core.lock().unwrap();
        core.install_theme(&path)
    };
    match result {
        Ok(_) => apply_and_return(&app),
        Err(e) => {
            // Still return the (unchanged) state on success paths; errors surface as Err.
            state.refresh_dock(true);
            Err(e.0)
        }
    }
}

#[tauri::command]
pub fn settings_create_theme(app: AppHandle, name: String) -> CmdResult {
    let state = app.state::<AppState>();
    let (result, folder) = {
        let mut core = state.core.lock().unwrap();
        let dock_id = active_dock_id(&state, &core);
        let r = core.create_theme_from_current(dock_id, name.trim());
        let folder = r.as_ref().ok().and_then(|t| t.directory.clone()).unwrap_or_else(|| core.themes.themes_directory().to_path_buf());
        (r, folder)
    };
    match result {
        Ok(_) => {
            crate::win32::launcher::launch_folder(&folder.to_string_lossy(), "themes");
            apply_and_return(&app)
        }
        Err(e) => Err(e.0),
    }
}

#[tauri::command]
pub fn settings_reload_themes(app: AppHandle) -> CmdResult {
    {
        let state = app.state::<AppState>();
        let mut core = state.core.lock().unwrap();
        core.reload_themes();
    }
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_open_themes_folder(app: AppHandle) -> CmdResult {
    let folder = {
        let state = app.state::<AppState>();
        let core = state.core.lock().unwrap();
        let _ = core.themes.ensure_author_guide();
        core.themes.themes_directory().to_path_buf()
    };
    crate::win32::launcher::launch_folder(&folder.to_string_lossy(), "themes");
    apply_and_return(&app)
}

#[tauri::command]
pub fn settings_export_theme(app: AppHandle, id: String) -> CmdResult {
    let picked = rfd::FileDialog::new()
        .set_file_name(format!("{id}.cedrotheme"))
        .add_filter("Cedro theme", &["cedrotheme"])
        .save_file();
    let Some(dest) = picked else {
        return apply_and_return(&app);
    };
    let state = app.state::<AppState>();
    let result = {
        let core = state.core.lock().unwrap();
        core.export_theme(&id, &dest)
    };
    match result {
        Ok(()) => apply_and_return(&app),
        Err(e) => Err(e.0),
    }
}

#[tauri::command]
pub fn settings_delete_theme(app: AppHandle, id: String) -> CmdResult {
    let state = app.state::<AppState>();
    let result = {
        let mut core = state.core.lock().unwrap();
        match core.delete_theme(&id) {
            Ok(ThemeDeleteOutcome::Deleted { .. }) => Ok(()),
            Ok(ThemeDeleteOutcome::Unavailable) => {
                let msg = core
                    .loc
                    .text_or("settings.themes.delete.unavailable", "The theme is no longer available. Refresh the theme list and try again.");
                Err(msg)
            }
            Err(e) => Err(e.0),
        }
    };
    match result {
        Ok(()) => apply_and_return(&app),
        Err(msg) => {
            state.refresh_dock(true);
            Err(msg)
        }
    }
}

#[allow(dead_code)]
fn _unused() {
    let _ = rfd_bytes_placeholder();
    let _ = base64::engine::general_purpose::STANDARD.encode(b"");
}
