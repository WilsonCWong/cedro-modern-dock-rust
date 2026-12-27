#![recursion_limit = "256"]

pub mod config;
pub mod core;
pub mod discreet;
pub mod dock;
pub mod localization;
pub mod model;
pub mod paths;
pub mod positioning;
pub mod program_resolver;
pub mod render;
pub mod settings;
pub mod theme;
pub mod theme_render;
pub mod win32;
pub mod window_title;

use crate::core::AppCore;
use crate::dock::messages::{WM_APP_REFRESH, WM_APP_WAKE};
use crate::win32::system::{self as winsystem, SingleInstanceGuard};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Installs a panic hook that appends crash details to `crash-log.txt`.
fn install_crash_logger() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let log_path = paths::crash_log_path();
        if let Some(dir) = log_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let line = format!("[PANIC] {info}\n");
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = f.write_all(line.as_bytes());
        }
        default_hook(info);
    }));
}

/// Exits the application cleanly: shuts the dock window down (unless already
/// done), ends the settings process and asks Tauri to terminate.
pub fn request_app_exit(app: &AppHandle, dock_already_shut_down: bool) {
    if !dock_already_shut_down {
        dock::shutdown_dock_if_running();
    }
    settings::close_settings_process();
    app.exit(0);
}

fn build_tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let (open_text, exit_text) = {
        let state = app.state::<settings::AppState>();
        let core = state.core.lock().unwrap();
        (core.loc.text("tray.openSettings"), core.loc.text("tray.exit"))
    };
    let open_item = MenuItem::with_id(app, "open_settings", &open_text, true, None::<&str>)?;
    let exit_item = MenuItem::with_id(app, "exit", &exit_text, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&open_item, &separator, &exit_item])
}

/// Rebuilds the tray menu with the current UI language (called by the dock
/// after a language change made in the settings process).
pub fn refresh_tray_menu(app: &AppHandle) {
    if let Ok(menu) = build_tray_menu(app)
        && let Some(tray) = app.tray_by_id("cedro-tray")
    {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_tray_menu(app)?;
    let icon = tauri::image::Image::from_bytes(include_bytes!("../assets/icons/cedro/logo_32.png"))?;
    TrayIconBuilder::with_id("cedro-tray")
        .icon(icon)
        .tooltip("Cedro Modern Dock")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open_settings" => settings::open_settings(app, None, None),
            "exit" => request_app_exit(app, false),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                settings::open_settings(tray.app_handle(), None, None);
            }
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    install_crash_logger();
    // Opt into per-monitor DPI awareness v2 (harmless if the manifest already
    // declares it). Coordinates stay in physical pixels everywhere.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single-instance guard: a second launch shows a localized warning and exits.
    let mut guard = Some(match SingleInstanceGuard::try_acquire() {
        Some(g) => g,
        None => {
            let language = {
                let mut repo = crate::config::ConfigRepository::default_location();
                repo.load().language
            };
            let message = crate::localization::bootstrap_text(language, "dialog.singleInstance.message");
            dock::dialogs::warning_box(&message, "Cedro Modern Dock");
            return;
        }
    });

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            settings::settings_get_state,
            settings::settings_wake,
            settings::settings_select_dock,
            settings::settings_add_dock,
            settings::settings_remove_dock,
            settings::settings_update,
            settings::settings_add_program,
            settings::settings_add_folder,
            settings::settings_add_module,
            settings::settings_add_separator,
            settings::settings_remove_item,
            settings::settings_move_item_up,
            settings::settings_move_item_down,
            settings::settings_move_item,
            settings::settings_set_language,
            settings::settings_apply_theme,
            settings::settings_import_theme,
            settings::settings_create_theme,
            settings::settings_reload_themes,
            settings::settings_open_themes_folder,
            settings::settings_export_theme,
            settings::settings_delete_theme,
        ])
        .setup(move |app| {
            let core = Arc::new(Mutex::new(AppCore::load_default()));
            // First run (no config yet): register auto-start so "Start with Windows"
            // is enabled by default, like the original app.
            if core.lock().unwrap().was_default_created {
                winsystem::enable_auto_start();
            }
            app.manage(settings::AppState {
                core: core.clone(),
                dock_hwnd: AtomicIsize::new(0),
                selected_dock_id: AtomicU32::new(0),
            });
            let host_hwnd = dock::create_dock_host(app.handle().clone(), core.clone())?;
            let state = app.state::<settings::AppState>();
            state.dock_hwnd.store(host_hwnd, Ordering::SeqCst);
            if let Err(e) = build_tray(app.handle()) {
                eprintln!("Failed to build tray icon: {e}");
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Cedro Modern Dock");

    app.run(move |_app_handle, event| {
        match event {
            RunEvent::ExitRequested { api, code, .. } => {
                // Keep running with no Tauri windows: the dock lives in its own
                // native window and the tray icon keeps the app alive.
                if code.is_none() {
                    api.prevent_exit();
                }
            }
            RunEvent::Exit => {
                dock::shutdown_dock_if_running();
                drop(guard.take());
            }
            _ => {}
        }
    });
}

/// Runs the settings window process
/// (`CedroModernDock.exe --settings <page> <dock_hwnd> <dock_id>`).
///
/// This process is spawned on demand by the dock and exits when the settings
/// window closes, so WebView2 memory is fully reclaimed afterwards.
pub fn run_settings(page: Option<usize>, dock_hwnd: isize, dock_id: Option<u32>) {
    install_crash_logger();
    // Match the dock's DPI awareness so monitor enumeration and geometry are
    // in physical pixels like the dock window.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            settings::settings_get_state,
            settings::settings_wake,
            settings::settings_select_dock,
            settings::settings_add_dock,
            settings::settings_remove_dock,
            settings::settings_update,
            settings::settings_add_program,
            settings::settings_add_folder,
            settings::settings_add_module,
            settings::settings_add_separator,
            settings::settings_remove_item,
            settings::settings_move_item_up,
            settings::settings_move_item_down,
            settings::settings_move_item,
            settings::settings_set_language,
            settings::settings_apply_theme,
            settings::settings_import_theme,
            settings::settings_create_theme,
            settings::settings_reload_themes,
            settings::settings_open_themes_folder,
            settings::settings_export_theme,
            settings::settings_delete_theme,
        ])
        .setup(move |app| {
            let core = Arc::new(Mutex::new(AppCore::load_default()));
            let initial_dock = {
                let core_guard = core.lock().unwrap();
                match dock_id {
                    Some(id) if core_guard.dock(id).is_some() => id,
                    _ => core_guard.default_dock_id(),
                }
            };
            app.manage(settings::AppState {
                core,
                dock_hwnd: AtomicIsize::new(dock_hwnd),
                selected_dock_id: AtomicU32::new(initial_dock),
            });
            settings::create_settings_window(app.handle(), page);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the settings window");
    app.run(|_app_handle, _event| {});
}

// Keep message constants referenced from the library entry point.
#[allow(dead_code)]
fn _refresh_dock(app: &AppHandle) {
    let state = app.state::<settings::AppState>();
    let hwnd = state.dock_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void)),
                WM_APP_REFRESH,
                WPARAM(1),
                LPARAM(0),
            );
            let _ = PostMessageW(
                Some(windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void)),
                WM_APP_WAKE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}
