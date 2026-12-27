//! The native dock window: a layered, no-activate, tool-window popup attached
//! to the desktop. Renders with tiny-skia + DirectWrite, animates hover zoom,
//! indicators and discreet mode, and owns the context menu, tooltip, window
//! preview popup and editing interactions.
//!
//! Everything here runs on the UI thread; background threads (window watcher,
//! icon extraction, preview queries) post results back through window
//! messages to `DockUi::handle_message`.

pub mod dialogs;
pub mod glyphs;
pub mod icon_cache;
pub mod layout;
pub mod menu;
pub mod messages;
pub mod preview;
pub mod render;
pub mod tooltip;

use self::icon_cache::{IconCache, SingleBitmap};
use self::layout::{compute_layout, insertion_index, DockLayout, DockSnapshot, LayoutKind, LayoutItem, RectD, Slot};
use self::menu::{MenuAction, MenuEntry, MenuWindow};
use self::messages::*;
use self::preview::{AnchorInfo, PreviewPopup};
use self::render::{pinned_icon_ref, render_dock, running_icon_ref, DockScene, IconRef};
use self::tooltip::TooltipWindow;
use crate::core::AppCore;
use crate::discreet::DiscreetModeState;
use crate::model::*;
use crate::positioning::resolve_position;
use crate::render::assets;
use crate::dock::render::compose_frame;
use crate::render::text::{FontWeight, TextEngine};
use crate::theme_render::TooltipPlacement;
use crate::win32::icons as winextract;
use crate::win32::launcher;
use crate::win32::layered::{create_popup_window, register_window_class, LayeredCanvas};
use crate::win32::mouse_hook::MouseClickObserver;
use crate::win32::util::*;
use crate::win32::window_query::{self, RunningWindowInfo};
use crate::win32::window_query::{activate_window, close_window, get_open_windows, get_taskbar_windows};
use std::cell::Cell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GWLP_USERDATA, IsWindowVisible, KillTimer,
    LoadCursorW, PostMessageW, SetCursor, SetTimer, SetWindowLongPtrW, ShowWindow,
    CREATESTRUCTW, HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_NOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOWNOACTIVATE, WM_APP, WM_CONTEXTMENU,
    WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, SIZE_MINIMIZED, SC_MINIMIZE,
};

pub const DOCK_CLASS: &str = "CedroDockWindow";
const DOCK_HOST_CLASS: &str = "CedroDockHost";
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

/// Coordinator window that owns every dock window and handles refresh/wake
/// messages from the settings process.
static HOST_PTR: AtomicIsize = AtomicIsize::new(0);
/// All live dock window handles (used to broadcast in-process refreshes).
static DOCK_HWNDS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

struct DockHost {
    hwnd: HWND,
    hwnd_isize: isize,
    app: AppHandle,
    core: Arc<Mutex<AppCore>>,
    docks: Vec<Box<DockUi>>,
    exited: bool,
}

impl DockHost {
    fn create(app: AppHandle, core: Arc<Mutex<AppCore>>) -> Result<Box<DockHost>, String> {
        unsafe {
            register_window_class(DOCK_HOST_CLASS, Some(host_wndproc));
            let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class_w = wide(DOCK_HOST_CLASS);
            let title_w = wide("Cedro Modern Dock Host");
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows::core::PCWSTR(class_w.as_ptr()),
                windows::core::PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let hwnd_isize = hwnd_raw(hwnd);
            let mut host = Box::new(DockHost {
                hwnd,
                hwnd_isize,
                app,
                core,
                docks: Vec::new(),
                exited: false,
            });
            host.sync_docks();
            Ok(host)
        }
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd_isize
    }

    fn broadcast(&self, msg: u32, wparam: usize, lparam: isize) {
        for ui in &self.docks {
            unsafe {
                let _ = PostMessageW(Some(ui.hwnd), msg, WPARAM(wparam), LPARAM(lparam));
            }
        }
    }

    fn publish_hwnds(&self) {
        if let Ok(mut list) = DOCK_HWNDS.lock() {
            *list = self.docks.iter().map(|ui| ui.hwnd_isize).collect();
        }
    }

    fn reload_and_sync(&mut self) {
        let old_language = self.core.lock().map(|c| c.config.language).ok();
        if let Ok(mut core) = self.core.lock() {
            core.reload_from_disk();
        }
        let new_language = self.core.lock().map(|c| c.config.language).ok();
        if old_language != new_language {
            crate::refresh_tray_menu(&self.app);
        }
        self.sync_docks();
    }

    fn sync_docks(&mut self) {
        let desired: Vec<u32> = match self.core.lock() {
            Ok(core) => core.config.docks.iter().map(|d| d.id).collect(),
            Err(_) => return,
        };
        // Destroy docks that were removed from config.
        let mut i = 0;
        while i < self.docks.len() {
            if desired.contains(&self.docks[i].dock_id) {
                i += 1;
            } else {
                let mut ui = self.docks.remove(i);
                if !ui.exited {
                    ui.exited = true;
                    ui.shutdown();
                }
            }
        }
        // Create missing docks.
        let mut created: Vec<u32> = Vec::new();
        for id in &desired {
            if self.docks.iter().any(|ui| ui.dock_id == *id) {
                continue;
            }
            match DockUi::create(self.app.clone(), self.core.clone(), *id) {
                Ok(mut ui) => {
                    let ptr = &mut *ui as *mut DockUi;
                    unsafe {
                        SetWindowLongPtrW(ui.hwnd, GWLP_USERDATA, ptr as isize);
                    }
                    self.docks.push(ui);
                    created.push(*id);
                }
                Err(e) => eprintln!("Failed to create dock window {id}: {e}"),
            }
        }
        // Refresh existing docks; newly created ones were initialized on creation.
        for ui in self.docks.iter_mut() {
            if created.contains(&ui.dock_id) {
                continue;
            }
            ui.refresh_from_core(false);
        }
        self.publish_hwnds();
    }

    fn shutdown(&mut self) {
        for mut ui in self.docks.drain(..) {
            if !ui.exited {
                ui.exited = true;
                ui.shutdown();
            }
        }
        if let Ok(mut list) = DOCK_HWNDS.lock() {
            list.clear();
        }
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Creates the coordinator window and one dock window per configured dock.
pub fn create_dock_host(app: AppHandle, core: Arc<Mutex<AppCore>>) -> Result<isize, String> {
    let host = DockHost::create(app, core)?;
    let hwnd = host.hwnd_raw();
    HOST_PTR.store(Box::into_raw(host) as isize, Ordering::SeqCst);
    Ok(hwnd)
}

/// Shuts all dock windows down if they are currently alive (used on app exit).
pub fn shutdown_dock_if_running() {
    let ptr = HOST_PTR.swap(0, Ordering::SeqCst) as *mut DockHost;
    if ptr.is_null() {
        return;
    }
    unsafe {
        let host = &mut *ptr;
        if !host.exited {
            host.exited = true;
            host.shutdown();
        }
    }
}

/// Asks the coordinator to exit the application (posted from a dock window so
/// the host can tear down every dock safely after the current message returns).
fn post_host_exit() {
    let ptr = HOST_PTR.load(Ordering::SeqCst) as *const DockHost;
    if ptr.is_null() {
        return;
    }
    let hwnd = unsafe { (*ptr).hwnd };
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_EXIT, WPARAM(0), LPARAM(0));
    }
}

/// Refreshes the other live dock windows from the shared in-memory core.
pub fn post_local_refresh_except(except_hwnd: Option<isize>) {
    let list = DOCK_HWNDS.lock().map(|l| l.clone()).unwrap_or_default();
    for hwnd in list {
        if Some(hwnd) == except_hwnd {
            continue;
        }
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd as *mut core::ffi::c_void)),
                WM_APP_REFRESH_LOCAL,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let ptr = HOST_PTR.load(Ordering::SeqCst) as *mut DockHost;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let host = &mut *ptr;
        match msg {
            WM_APP_REFRESH => {
                let _ = (wparam, lparam);
                host.reload_and_sync();
                LRESULT(0)
            }
            WM_APP_WAKE => {
                host.broadcast(WM_APP_WAKE, 0, 0);
                LRESULT(0)
            }
            WM_APP_SETTINGS_CLOSED => {
                host.broadcast(WM_APP_WAKE, 0, 0);
                LRESULT(0)
            }
            WM_APP_EXIT => {
                let app = host.app.clone();
                crate::request_app_exit(&app, false);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn dock_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockUi;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ui = &mut *ptr;
        ui.handle_message(hwnd, msg, wparam, lparam)
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Easing {
    Linear,
    CubicOut,
    BackOut,
}

fn ease(easing: Easing, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match easing {
        Easing::Linear => t,
        Easing::CubicOut => 1.0 - (1.0 - t).powi(3),
        Easing::BackOut => {
            // Avalonia BackEaseOut: 1 - EaseInCore(1 - t), EaseInCore(x) = x^3 - x*sin(x*PI).
            let x = 1.0 - t;
            1.0 - (x * x * x - x * (x * std::f64::consts::PI).sin())
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct AnimValue {
    current: f64,
    from: f64,
    target: f64,
    start: Instant,
    duration_ms: f64,
    easing: Easing,
}

impl AnimValue {
    fn new(value: f64) -> Self {
        AnimValue {
            current: value,
            from: value,
            target: value,
            start: Instant::now(),
            duration_ms: 0.0,
            easing: Easing::Linear,
        }
    }
    fn set_target(&mut self, target: f64, duration_ms: f64, easing: Easing, now: Instant) {
        if (self.target - target).abs() < 1e-9 {
            return;
        }
        self.from = self.current;
        self.target = target;
        self.start = now;
        self.duration_ms = duration_ms;
        self.easing = easing;
    }
    /// Advances the animation; returns true while still animating.
    fn tick(&mut self, now: Instant) -> bool {
        if (self.current - self.target).abs() < 1e-6 {
            self.current = self.target;
            return false;
        }
        if self.duration_ms <= 0.0 {
            self.current = self.target;
            return false;
        }
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        if elapsed >= self.duration_ms {
            self.current = self.target;
            return false;
        }
        let t = elapsed / self.duration_ms;
        self.current = self.from + (self.target - self.from) * ease(self.easing, t);
        true
    }
    fn is_animating(&self) -> bool {
        (self.current - self.target).abs() > 1e-6
    }
}

// ---------------------------------------------------------------------------
// Slots & background messages
// ---------------------------------------------------------------------------

pub struct PinnedSlot {
    pub model_index: usize,
    pub item: DockItem,
    pub label: String,
    scale_anim: AnimValue,
    indicator_anim: AnimValue,
    pub running: bool,
    pub icon: Option<IconRef>,
}

#[derive(Clone)]
pub struct RunningApp {
    pub exe_path: String,
    pub label: String,
    pub window_handle: isize,
    scale_anim: AnimValue,
    pub icon: Option<IconRef>,
}

pub struct WatcherResult {
    pub taskbar: Vec<RunningWindowInfo>,
    pub running_pinned: Vec<String>,
    pub recycle_bin_empty: bool,
}

pub struct IconReadyMsg {
    /// Cache prefix to invalidate (e.g. "program:<exe>" / "folder:<folder>").
    pub prefix: String,
    /// False when extraction produced no cache file, so it is not retried
    /// immediately (which would spin a worker thread in a tight loop).
    pub cached: bool,
}

pub struct PreviewResultMsg {
    pub request_id: u64,
    pub label: String,
    pub exe_path: String,
    pub windows: Vec<(isize, String)>,
}

fn post_ptr(hwnd: isize, msg: u32, ptr: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut core::ffi::c_void)), msg, WPARAM(0), LPARAM(ptr));
    }
}

#[derive(Clone, Copy)]
struct WindowDrag {
    start_cursor: (i32, i32),
    start_win: (i32, i32),
}

#[derive(Default)]
struct DragState {
    /// A left press landed on a pinned item while icons are unlocked.
    armed: bool,
    model_index: Option<usize>,
    original_visual: usize,
    start: (f64, f64),
    /// Pointer moved past the drag threshold; live reordering is active.
    active: bool,
}

struct OpenMenu {
    main: MenuWindow,
    submenu: Option<MenuWindow>,
    submenu_parent_row: Option<usize>,
    hook: MouseClickObserver,
}

struct Timers {
    animation: bool,
    discreet: bool,
    fade: bool,
}

pub struct DockUi {
    pub(crate) dock_id: u32,
    hwnd: HWND,
    hwnd_isize: isize,
    core: Arc<Mutex<AppCore>>,
    app: AppHandle,
    scale: f64,
    snapshot: DockSnapshot,
    pinned: Vec<PinnedSlot>,
    running: Vec<RunningApp>,
    layout: DockLayout,
    hovered: Option<Slot>,
    pressed: Option<Slot>,
    mouse_in_window: bool,
    drag: DragState,
    window_drag: Option<WindowDrag>,
    // discreet mode
    discreet_state: DiscreetModeState,
    discreet_idle: bool,
    bar_opacity: AnimValue,
    bar_scale: AnimValue,
    // rendering
    canvas: LayeredCanvas,
    scene_pixmap: Option<Pixmap>,
    frame_pixmap: Option<Pixmap>,
    text: Option<TextEngine>,
    icons: IconCache,
    skin: SingleBitmap,
    win_x: i32,
    win_y: i32,
    // tooltip
    tooltip: Option<TooltipWindow>,
    tooltip_slot: Option<Slot>,
    // preview
    preview: PreviewPopup,
    preview_request_id: u64,
    preview_request_slot: Option<Slot>,
    preview_anchor_slot: Option<Slot>,
    preview_exe: String,
    preview_label: String,
    // menu
    menu: Option<OpenMenu>,
    // watcher / async
    watch_paths: Arc<Mutex<Vec<String>>>,
    watcher_stop: Arc<AtomicBool>,
    has_recycle_bin: Arc<AtomicBool>,
    recycle_poll_now: Arc<AtomicBool>,
    pending_extracts: HashSet<String>,
    recycle_bin_empty: bool,
    timers: Timers,
    // state
    exited: bool,
}

impl DockUi {
    /// Creates the dock window for `dock_id`, loads state and paints the first frame.
    pub fn create(app: AppHandle, core: Arc<Mutex<AppCore>>, dock_id: u32) -> Result<Box<DockUi>, String> {
        unsafe {
            register_window_class(DOCK_CLASS, Some(dock_wndproc));
            let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class_w = wide(DOCK_CLASS);
            let title_w = wide("Cedro Modern Dock");
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                windows::core::PCWSTR(class_w.as_ptr()),
                windows::core::PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let hwnd_isize = hwnd_raw(hwnd);

            // Dock-specific window behavior: no taskbar/Alt-Tab, no activation,
            // owned by the desktop so Win+D keeps it visible and normal windows
            // cover it.
            let ex = GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE) as u32;
            let new_ex = (ex | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0) & !WS_EX_APPWINDOW.0;
            SetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE, new_ex as isize);
            attach_to_desktop(hwnd);
            DragAcceptFiles(hwnd, true);
            // Expose this window's dock id so the settings process can find the
            // matching dock window (e.g. to seed dynamic positioning).
            {
                let prop_name = wide("CedroDockId");
                let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                    hwnd,
                    windows::core::PCWSTR(prop_name.as_ptr()),
                    Some(windows::Win32::Foundation::HANDLE(dock_id as usize as *mut core::ffi::c_void)),
                );
            }

            let preview = PreviewPopup::new(hwnd_isize).ok_or("failed to create preview popup")?;
            let tooltip = TooltipWindow::new();

            let scale = dpi_scale(hwnd);
            let snapshot = take_snapshot(&core, dock_id);
            let layout = compute_layout(&snapshot, &[], 0, scale);
            let mut ui = Box::new(DockUi {
                dock_id,
                hwnd,
                hwnd_isize,
                core: core.clone(),
                app,
                scale,
                snapshot,
                pinned: Vec::new(),
                running: Vec::new(),
                layout,
                hovered: None,
                pressed: None,
                mouse_in_window: false,
                drag: DragState::default(),
                window_drag: None,
                discreet_state: DiscreetModeState::new(),
                discreet_idle: false,
                bar_opacity: AnimValue::new(1.0),
                bar_scale: AnimValue::new(1.0),
                canvas: LayeredCanvas::new(1, 1).ok_or("failed to create dock canvas")?,
                scene_pixmap: None,
                frame_pixmap: None,
                text: TextEngine::new(),
                icons: IconCache::new(),
                skin: SingleBitmap::new(),
                win_x: 0,
                win_y: 0,
                tooltip,
                tooltip_slot: None,
                preview,
                preview_request_id: 0,
                preview_request_slot: None,
                preview_anchor_slot: None,
                preview_exe: String::new(),
                preview_label: String::new(),
                menu: None,
                watch_paths: Arc::new(Mutex::new(Vec::new())),
                watcher_stop: Arc::new(AtomicBool::new(false)),
                has_recycle_bin: Arc::new(AtomicBool::new(false)),
                recycle_poll_now: Arc::new(AtomicBool::new(false)),
                pending_extracts: HashSet::new(),
                recycle_bin_empty: false,
                timers: Timers {
                    animation: false,
                    discreet: false,
                    fade: false,
                },
                exited: false,
            });
            ui.initialize();
            Ok(ui)
        }
    }

    fn initialize(&mut self) {
        self.refresh_from_core(true);
        self.start_watcher();
        self.render_now();
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd_isize
    }

    // ------------------------------------------------------------------
    // Snapshot / refresh
    // ------------------------------------------------------------------

    fn refresh_from_core(&mut self, initial: bool) {
        let old_bar_pos = self.bar_pos_px();
        self.snapshot = take_snapshot(&self.core, self.dock_id);
        // In static mode the dock may target another monitor: use that
        // monitor's DPI so the layout matches before the window moves there
        // (a child desktop window does not reliably receive WM_DPICHANGED).
        self.scale = if self.snapshot.model.positioning_mode == PositioningMode::Static {
            monitor_dpi_for_device(self.snapshot.model.static_monitor.as_deref())
                .map(|dpi| dpi as f64 / 96.0)
                .unwrap_or_else(|| dpi_scale(self.hwnd))
        } else {
            dpi_scale(self.hwnd)
        };
        let snapshot = self.snapshot.clone();
        let has_recycle_bin = snapshot
            .model
            .items
            .iter()
            .any(|it| matches!(it, DockItem::WindowsModule(m) if m.module == "trash"));
        let was_has_recycle_bin = self.has_recycle_bin.swap(has_recycle_bin, Ordering::SeqCst);
        if has_recycle_bin && !was_has_recycle_bin {
            self.recycle_bin_empty = launcher::recycle_bin_is_empty();
        }

        // Rebuild pinned slots, preserving live running/scale state by identity.
        // A hidden Settings item stays in the model (so it can be toggled back
        // in place) but is omitted from the visible dock.
        let old_pinned = std::mem::take(&mut self.pinned);
        let hide_settings = snapshot.model.hide_settings_item;
        for (i, item) in snapshot.model.items.iter().enumerate() {
            if hide_settings && item.is_settings() {
                continue;
            }
            let label = snapshot.loc.dock_item_label(item);
            let mut slot = PinnedSlot {
                model_index: i,
                item: item.clone(),
                label,
                scale_anim: AnimValue::new(1.0),
                indicator_anim: AnimValue::new(0.0),
                running: false,
                icon: None,
            };
            if let Some(old) = old_pinned.iter().find(|p| p.model_index == i) {
                slot.running = old.running;
                slot.indicator_anim = AnimValue::new(if old.running { 1.0 } else { 0.0 });
            }
            self.pinned.push(slot);
        }
        // Hovered/pressed slots follow the rebuilt list only if still valid.
        if let Some(Slot::Pinned(i)) = self.hovered
            && i >= self.pinned.len()
        {
            self.hovered = None;
        }
        if let Some(Slot::Pinned(i)) = self.pressed
            && i >= self.pinned.len()
        {
            self.pressed = None;
        }
        if self.pinned.iter().any(|p| p.item.is_separator())
            && let Some(Slot::Pinned(i)) = self.hovered
            && self.pinned[i].item.is_separator()
        {
            self.hovered = None;
        }
        self.drag = DragState::default();

        self.hide_tooltip();
        self.close_menu();
        if self.preview.visible || self.preview.hide_after_fade {
            self.hide_preview();
        }

        // Watcher paths: pinned program executable paths.
        let paths: Vec<String> = snapshot
            .model
            .items
            .iter()
            .filter_map(|it| it.executable_path().map(str::to_string))
            .collect();
        if let Ok(mut w) = self.watch_paths.lock() {
            *w = paths;
        }

        // Layout & window.
        self.relayout(initial, old_bar_pos);
        self.update_icon_refs();
        self.ensure_icons();

        // Discreet mode timer.
        if snapshot.model.discreet_mode {
            if !self.timers.discreet {
                self.start_timer(TIMER_DISCREET, DISCREET_POLL_MS);
                self.timers.discreet = true;
            }
        } else {
            if self.timers.discreet {
                self.stop_timer(TIMER_DISCREET);
                self.timers.discreet = false;
            }
            self.wake_discreet();
        }
        self.update_item_targets();
        self.ensure_animation_timer();
        self.needs_immediate_render();
    }

    fn needs_immediate_render(&mut self) {
        // Rendering synchronously keeps even one-off actions (theme switch,
        // menu close, language change) visually immediate.
        self.render_now();
    }

    fn bar_pos_px(&self) -> (f64, f64) {
        if let Some(r) = window_rect(self.hwnd) {
            let ho = (self.layout.headroom_dip as f64 * self.scale).round();
            (r.left as f64 + ho, r.top as f64 + ho)
        } else {
            ((self.win_x + self.layout.headroom_px) as f64, (self.win_y + self.layout.headroom_px) as f64)
        }
    }

    fn bar_origin_px(&self) -> (f64, f64) {
        self.bar_pos_px()
    }

    /// Maps a visual pinned insertion index (0..=visible count) to the
    /// underlying model index, accounting for hidden items.
    fn model_insert_index(&self, visual_index: usize) -> usize {
        match self.pinned.get(visual_index) {
            Some(p) => p.model_index,
            None => self.snapshot.model.items.len(),
        }
    }

    fn relayout(&mut self, initial: bool, old_bar_pos: (f64, f64)) {
        let pinned_items: Vec<DockItem> = self.pinned.iter().map(|p| p.item.clone()).collect();
        let layout = compute_layout(&self.snapshot, &pinned_items, self.running.len(), self.scale);
        self.layout = layout;
        // Publish the headroom in physical pixels so other modules (e.g. the
        // settings command that seeds the dynamic position) can convert the
        // window rect into the visible bar rect.
        self.publish_headroom();
        self.resize_surfaces();
        self.apply_position(initial, old_bar_pos);
    }

    fn resize_surfaces(&mut self) {
        let w = self.layout.win_w_px.max(1);
        let h = self.layout.win_h_px.max(1);
        let _ = self.canvas.ensure_size(w, h);
        let need_new = self.scene_pixmap.as_ref().map(|p| p.width() != w as u32 || p.height() != h as u32).unwrap_or(true);
        if need_new {
            self.scene_pixmap = Pixmap::new(w as u32, h as u32);
            self.frame_pixmap = Pixmap::new(w as u32, h as u32);
        }
    }

    fn apply_position(&mut self, initial: bool, old_bar_pos: (f64, f64)) {
        let s = self.scale;
        let model = &self.snapshot.model;
        let bar_w = self.layout.bar_w * s;
        let bar_h = self.layout.bar_h * s;
        let work = monitor_work_area_for_device(model.static_monitor.as_deref());
        let (bx, by) = if model.positioning_mode == PositioningMode::Dynamic {
            if initial {
                resolve_position(model, None, bar_w, bar_h)
            } else {
                old_bar_pos
            }
        } else {
            resolve_position(model, work, bar_w, bar_h)
        };
        self.win_x = bx.round() as i32 - self.layout.headroom_px;
        self.win_y = by.round() as i32 - self.layout.headroom_px;
        debug_log(&format!(
            "apply_position initial={initial} mode={:?} anchor={:?}/{:?} work={:?} bar={}x{} bx={} by={} headroom={} -> win=({}, {}) win_size={}x{}",
            model.positioning_mode, model.horizontal_anchor, model.vertical_anchor, work, bar_w, bar_h, bx, by, self.layout.headroom_px, self.win_x, self.win_y, self.layout.win_w_px, self.layout.win_h_px
        ));
        // The dock is parented to the desktop window, which spans the virtual
        // screen and may start at a negative origin: convert screen -> parent
        // client coordinates for the move.
        set_window_screen_rect(
            self.hwnd,
            self.win_x,
            self.win_y,
            self.layout.win_w_px,
            self.layout.win_h_px,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        debug_log(&format!("  after SetWindowPos: rect={:?}", window_rect(self.hwnd)));
    }

    fn update_icon_refs(&mut self) {
        for slot in self.pinned.iter_mut() {
            slot.icon = match &slot.item {
                DockItem::Separator(_) => None,
                _ => pinned_icon_ref(&slot.item, self.recycle_bin_empty),
            };
        }
        for app in self.running.iter_mut() {
            app.icon = running_icon_ref(&app.exe_path);
        }
    }

    fn tint_rgb(&self) -> Option<[u8; 3]> {
        if self.snapshot.model.tint_icons {
            Some(assets::parse_rgb(&self.snapshot.model.tint_color_rgb))
        } else {
            None
        }
    }

    fn ensure_icons(&mut self) {
        // Pinned items: programs without a cached PNG, folders without a cached PNG.
        let mut jobs: Vec<ExtractJob> = Vec::new();
        for (i, item) in self.snapshot.model.items.iter().enumerate() {
            let _ = i;
            match item {
                DockItem::Program(p) => {
                    if !p.path.is_empty() && !winextract::cached_program_icon_path(&p.path).is_file() {
                        jobs.push(ExtractJob::Program(p.path.clone()));
                    }
                }
                DockItem::Folder(f) => {
                    if !f.path.is_empty() && !winextract::cached_folder_icon_path(&f.path).is_file() {
                        jobs.push(ExtractJob::Folder(f.path.clone()));
                    }
                }
                _ => {}
            }
        }
        for app in &self.running {
            let file_name = std::path::Path::new(&app.exe_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if file_name.eq_ignore_ascii_case("SystemSettings.exe") {
                continue;
            }
            if !app.exe_path.is_empty() && !winextract::cached_program_icon_path(&app.exe_path).is_file() {
                jobs.push(ExtractJob::Running {
                    exe: app.exe_path.clone(),
                    window: app.window_handle,
                });
            }
        }
        for job in jobs {
            self.spawn_extract(job);
        }
    }

    fn spawn_extract(&mut self, job: ExtractJob) {
        let (key, prefix) = match &job {
            ExtractJob::Program(exe) => (format!("program:{exe}"), format!("program:{exe}")),
            ExtractJob::Folder(folder) => (format!("folder:{folder}"), format!("folder:{folder}")),
            ExtractJob::Running { exe, .. } => (format!("program:{exe}"), format!("program:{exe}")),
        };
        if !self.pending_extracts.insert(key) {
            return;
        }
        let hwnd = self.hwnd_isize;
        std::thread::spawn(move || {
            let cached = match job {
                ExtractJob::Program(exe) => winextract::extract_and_cache_icon(&exe).is_some(),
                ExtractJob::Folder(folder) => winextract::extract_and_cache_folder_icon(&folder).is_some(),
                ExtractJob::Running { exe, window } => {
                    if winextract::extract_and_cache_icon(&exe).is_none() {
                        if winextract::extract_and_cache_window_icon(&exe, window).is_none() {
                            winextract::extract_and_cache_appx_icon(&exe).is_some()
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
            };
            let msg = Box::into_raw(Box::new(IconReadyMsg { prefix, cached }));
            post_ptr(hwnd, WM_APP_ICON_READY, msg as isize);
        });
    }

    fn start_watcher(&mut self) {
        let hwnd = self.hwnd_isize;
        let paths = self.watch_paths.clone();
        let stop = self.watcher_stop.clone();
        let has_recycle_bin = self.has_recycle_bin.clone();
        let recycle_poll_now = self.recycle_poll_now.clone();
        std::thread::spawn(move || {
            // SHQueryRecycleBinW is several times cheaper in an STA.
            let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let mut recycle_bin_empty = false;
            let mut last_recycle_poll: Option<Instant> = None;
            while !stop.load(Ordering::SeqCst) {
                let taskbar = get_taskbar_windows();
                let pinned: Vec<String> = paths.lock().map(|p| p.clone()).unwrap_or_default();
                let mut running_pinned = Vec::new();
                for exe in pinned {
                    if !get_open_windows(&exe).is_empty() {
                        running_pinned.push(exe);
                    }
                }
                let force_recycle_poll = recycle_poll_now.swap(false, Ordering::SeqCst);
                if has_recycle_bin.load(Ordering::SeqCst) {
                    let due = force_recycle_poll
                        || last_recycle_poll
                            .map(|at| at.elapsed() >= Duration::from_millis(RECYCLE_BIN_POLL_INTERVAL_MS))
                            .unwrap_or(true);
                    if due {
                        recycle_bin_empty = launcher::recycle_bin_is_empty();
                        last_recycle_poll = Some(Instant::now());
                    }
                } else {
                    recycle_bin_empty = false;
                    last_recycle_poll = None;
                }
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let msg = Box::into_raw(Box::new(WatcherResult { taskbar, running_pinned, recycle_bin_empty }));
                post_ptr(hwnd, WM_APP_WATCHER, msg as isize);
                // Sleep 1200 ms in small slices so exit and forced polls are responsive.
                for _ in 0..24 {
                    if stop.load(Ordering::SeqCst) || recycle_poll_now.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            if com_initialized {
                unsafe { CoUninitialize() };
            }
        });
    }

    // ------------------------------------------------------------------
    // Timers
    // ------------------------------------------------------------------

    fn start_timer(&mut self, id: usize, ms: u32) {
        unsafe {
            SetTimer(Some(self.hwnd), id, ms, None);
        }
    }

    fn stop_timer(&mut self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), id);
        }
    }

    fn ensure_animation_timer(&mut self) {
        let animating = self.pinned.iter().any(|p| p.scale_anim.is_animating() || p.indicator_anim.is_animating())
            || self.running.iter().any(|r| r.scale_anim.is_animating())
            || self.bar_opacity.is_animating()
            || self.bar_scale.is_animating();
        if animating && !self.timers.animation {
            self.start_timer(TIMER_ANIMATION, ANIMATION_INTERVAL_MS);
            self.timers.animation = true;
        }
    }

    fn ensure_fade_timer(&mut self) {
        if self.preview.visible && ((self.preview.fade - self.preview.fade_target).abs() > 1e-4 || self.preview.rows.iter().any(|r| (r.close_alpha - r.close_target).abs() > 0.5)) {
            if !self.timers.fade {
                self.start_timer(TIMER_PREVIEW_FADE, PREVIEW_FADE_TICK_MS);
                self.timers.fade = true;
            }
        }
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    fn render_now(&mut self) {
        let w = self.layout.win_w_px.max(1);
        let h = self.layout.win_h_px.max(1);
        if !self.canvas.ensure_size(w, h) {
            return;
        }
        if self.scene_pixmap.as_ref().map(|p| p.width() != w as u32 || p.height() != h as u32).unwrap_or(true) {
            self.resize_surfaces();
        }
        let (Some(mut scene_pix), Some(mut frame_pix)) = (self.scene_pixmap.take(), self.frame_pixmap.take()) else {
            return;
        };
        scene_pix.data_mut().fill(0);
        frame_pix.data_mut().fill(0);

        let pinned_icons: Vec<Option<IconRef>> = self.pinned.iter().map(|p| p.icon.clone()).collect();
        let running_icons: Vec<Option<IconRef>> = self.running.iter().map(|r| r.icon.clone()).collect();
        let mut item_scales: Vec<f64> = self.pinned.iter().map(|p| p.scale_anim.current).collect();
        item_scales.extend(self.running.iter().map(|r| r.scale_anim.current));
        let mut indicator_opacity: Vec<f64> = self.pinned.iter().map(|p| p.indicator_anim.current).collect();
        indicator_opacity.extend(self.running.iter().map(|_| 1.0));
        let dragging = if self.drag.active {
            self.drag
                .model_index
                .and_then(|mi| self.pinned.iter().position(|p| p.model_index == mi))
                .map(Slot::Pinned)
        } else {
            None
        };
        let tint = self.tint_rgb();
        {
            let layout = &self.layout;
            let snapshot = &self.snapshot;
            let scene = DockScene {
                snapshot,
                layout,
                pinned_icons: &pinned_icons,
                running_icons: &running_icons,
                item_scales: &item_scales,
                indicator_opacity: &indicator_opacity,
                dragging,
                tint,
            };
            render_dock(&mut scene_pix, &scene, &mut self.icons, &mut self.skin);
        }
        let s = self.scale as f32;
        let ho = self.layout.headroom_px as f32;
        let bar_center = (ho + (w as f32 - 2.0 * ho) / 2.0, ho + (h as f32 - 2.0 * ho) / 2.0);
        compose_frame(&mut frame_pix, &scene_pix, bar_center, self.bar_scale.current, self.bar_opacity.current);
        self.canvas.copy_from_pixmap(&frame_pix);
        if let Ok(dir) = std::env::var("CEDRO_DUMP_DIR") {
            static FRAME_NO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = FRAME_NO.fetch_add(1, Ordering::Relaxed);
            if n < 80 {
                let _ = frame_pix.save_png(&std::path::Path::new(&dir).join(format!("dock_{n:03}.png")));
            }
        }
        self.scene_pixmap = Some(scene_pix);
        self.frame_pixmap = Some(frame_pix);
        let has_content = !self.pinned.is_empty() || !self.running.is_empty();
        if has_content {
            // Use the live window position (the OS move loop can change it).
            if let Some(r) = window_rect(self.hwnd) {
                self.win_x = r.left;
                self.win_y = r.top;
            }
            self.canvas.present(self.hwnd, self.win_x, self.win_y);
            if std::env::var_os("CEDRO_DEBUG").is_some() {
                debug_log(&format!("  after present({}, {}): rect={:?} origin={:?}", self.win_x, self.win_y, window_rect(self.hwnd), parent_client_origin(self.hwnd)));
            }
            unsafe {
                if !IsWindowVisible(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
            }
        } else {
            // No visible items and no running apps (e.g. the Settings item is
            // hidden and the dock has no other items): keep the window hidden.
            unsafe {
                if IsWindowVisible(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
        let _ = s;
    }

    // ------------------------------------------------------------------
    // Hover / press / animation targets
    // ------------------------------------------------------------------

    fn zoom(&self) -> f64 {
        self.snapshot.style.hover_zoom
    }

    fn slot_is_button(&self, slot: Slot) -> bool {
        match slot {
            Slot::Pinned(i) => self.pinned.get(i).map(|p| !p.item.is_separator()).unwrap_or(false),
            Slot::Running(i) => i < self.running.len(),
        }
    }

    fn update_item_targets(&mut self) {
        let now = Instant::now();
        let zoom = self.zoom();
        let hovered = self.hovered;
        let pressed = self.pressed;
        for (i, slot) in self.pinned.iter_mut().enumerate() {
            let s = Slot::Pinned(i);
            let target = if pressed == Some(s) {
                zoom.min(1.0_f64.max(zoom * 0.9))
            } else if hovered == Some(s) {
                zoom
            } else {
                1.0
            };
            // Pressed scale = max(1, hoverZoom * 0.9).
            let target = if pressed == Some(s) { 1.0f64.max(zoom * 0.9) } else { target };
            slot.scale_anim.set_target(target, 300.0, Easing::CubicOut, now);
            if slot.item.is_program() {
                let ind_target = if slot.running { 1.0 } else { 0.0 };
                slot.indicator_anim.set_target(ind_target, 250.0, Easing::Linear, now);
            }
        }
        for (i, app) in self.running.iter_mut().enumerate() {
            let s = Slot::Running(i);
            let target = if pressed == Some(s) {
                1.0f64.max(zoom * 0.9)
            } else if hovered == Some(s) {
                zoom
            } else {
                1.0
            };
            app.scale_anim.set_target(target, 300.0, Easing::CubicOut, now);
        }
        self.ensure_animation_timer();
    }

    fn slot_label(&self, slot: Slot) -> String {
        match slot {
            Slot::Pinned(i) => self.pinned.get(i).map(|p| p.label.clone()).unwrap_or_default(),
            Slot::Running(i) => self.running.get(i).map(|r| r.label.clone()).unwrap_or_default(),
        }
    }

    fn cursor_bar_local(&self) -> Option<(f64, f64)> {
        let (cx, cy) = cursor_pos()?;
        let (bx, by) = self.bar_origin_px();
        Some(((cx as f64 - bx) / self.scale, (cy as f64 - by) / self.scale))
    }

    fn hit_test_cursor(&self) -> Option<&LayoutItem> {
        let (x, y) = self.cursor_bar_local()?;
        self.layout.hit_test(x, y)
    }

    fn slot_at_cursor(&self) -> Option<Slot> {
        let item = self.hit_test_cursor()?;
        match item.kind {
            LayoutKind::Button => item.slot,
            LayoutKind::Separator { .. } => None,
        }
    }

    fn start_tooltip_timer(&mut self) {
        self.stop_timer(TIMER_TOOLTIP);
        self.start_timer(TIMER_TOOLTIP, TOOLTIP_DELAY_MS);
    }

    fn hide_tooltip(&mut self) {
        if self.timers_has_tooltip() {
            self.stop_timer(TIMER_TOOLTIP);
        }
        self.tooltip_slot = None;
        if let Some(t) = self.tooltip.as_mut() {
            t.hide();
        }
    }

    fn timers_has_tooltip(&self) -> bool {
        // No dedicated flag needed: killing an inactive timer is harmless.
        true
    }

    fn show_tooltip_for_hovered(&mut self) {
        let Some(slot) = self.hovered else { return };
        if Some(slot) != self.tooltip_slot || !self.slot_is_button(slot) || self.menu.is_some() || self.drag.active {
            return;
        }
        let Some(item) = self.layout.find_slot(slot) else { return };
        let Some(text) = Some(self.slot_label(slot)) else { return };
        if text.is_empty() {
            return;
        }
        let (bx, by) = self.bar_origin_px();
        let s = self.scale as f32;
        let anchor = (
            bx as f32 + item.rect.x as f32 * s,
            by as f32 + item.rect.y as f32 * s,
            item.rect.w as f32 * s,
            item.rect.h as f32 * s,
        );
        let placement = Self::placement_for(&self.snapshot, &self.layout);
        let gap = crate::theme_render::tooltip_gap(self.layout.icon_size, self.snapshot.style.hover_zoom) as f32 * s;
        let work = work_area_for_point((anchor.0 + anchor.2 / 2.0) as i32, (anchor.1 + anchor.3 / 2.0) as i32);
        let colors = self.snapshot.popup.tooltip.clone();
        let scale = self.scale;
        let has_text_engine = self.text.is_some();
        let has_tooltip = self.tooltip.is_some();
        debug_log(&format!("show_tooltip text={text:?} text_engine={has_text_engine} tooltip={has_tooltip} anchor={anchor:?} placement={placement:?} gap={gap}"));
        if let Some(text_engine) = self.text.as_mut()
            && let Some(tip) = self.tooltip.as_mut()
        {
            let ok = tip.show(&text, scale, &colors, anchor, placement, gap, work, text_engine);
            debug_log(&format!("show_tooltip result={ok}"));
        }
    }

    fn on_hover_changed(&mut self, new_hover: Option<Slot>) {
        let old = self.hovered;
        if old == new_hover {
            return;
        }
        self.hovered = new_hover;
        if new_hover.is_none() {
            self.hide_tooltip();
            // Leaving items arms the preview hide debounce; it re-checks the
            // cursor position and keeps the popup open while hovered.
            self.stop_timer(TIMER_PREVIEW_HIDE);
            if self.preview.visible {
                self.start_timer(TIMER_PREVIEW_HIDE, PREVIEW_HIDE_DEBOUNCE_MS);
            }
        } else if let Some(slot) = new_hover {
            self.tooltip_slot = Some(slot);
            if let Some(t) = self.tooltip.as_mut() {
                t.hide();
            }
            self.start_tooltip_timer();
            self.stop_timer(TIMER_PREVIEW_HIDE);
            self.request_preview(slot);
        }
        self.update_item_targets();
        self.render_now();
    }

    // ------------------------------------------------------------------
    // Preview popup orchestration
    // ------------------------------------------------------------------

    fn aspect_exe_label(&self, slot: Slot) -> Option<(String, String)> {
        match slot {
            Slot::Pinned(i) => {
                let p = self.pinned.get(i)?;
                match &p.item {
                    DockItem::Program(prog) => Some((prog.executable_path().to_string(), p.label.clone())),
                    _ => None,
                }
            }
            Slot::Running(i) => {
                let r = self.running.get(i)?;
                Some((r.exe_path.clone(), r.label.clone()))
            }
        }
    }

    fn request_preview(&mut self, slot: Slot) {
        let Some((exe, label)) = self.aspect_exe_label(slot) else {
            return;
        };
        self.preview_request_id += 1;
        let rid = self.preview_request_id;
        self.preview_request_slot = Some(slot);
        self.preview_exe = exe.clone();
        self.preview_label = label.clone();
        let hwnd = self.hwnd_isize;
        std::thread::spawn(move || {
            let windows: Vec<(isize, String)> = get_open_windows(&exe).into_iter().map(|w| (w.handle, w.title)).collect();
            let msg = Box::into_raw(Box::new(PreviewResultMsg {
                request_id: rid,
                label,
                exe_path: exe,
                windows,
            }));
            post_ptr(hwnd, WM_APP_PREVIEW_RESULT, msg as isize);
        });
    }

    fn anchor_info_for_slot(&self, slot: Slot) -> Option<AnchorInfo> {
        let item = self.layout.find_slot(slot)?;
        let (bx, by) = self.bar_origin_px();
        let s = self.scale;
        let bar_w_px = self.layout.bar_w * s;
        let bar_h_px = self.layout.bar_h * s;
        Some(AnchorInfo {
            anchor_rect_px: (
                (bx + item.rect.x * s) as f32,
                (by + item.rect.y * s) as f32,
                (item.rect.w * s) as f32,
                (item.rect.h * s) as f32,
            ),
            bar_rect_px: (bx as f32, by as f32, bar_w_px as f32, bar_h_px as f32),
            anchor_local: item.rect.clone(),
            bar_w_dip: self.layout.bar_w,
            bar_h_dip: self.layout.bar_h,
            zoom: self.snapshot.style.hover_zoom,
            vertical_dock: self.layout.vertical,
            horizontal_anchor: self.snapshot.model.horizontal_anchor,
        })
    }

    fn show_preview_rows(&mut self, windows: Vec<(isize, String)>, label: &str, exe_path: &str, anchor_slot: Slot) {
        let Some(anchor) = self.anchor_info_for_slot(anchor_slot) else {
            return;
        };
        let scale = self.scale;
        let color_rgb = self.snapshot.surface.preview_color_rgb();
        let rounding = self.snapshot.surface.corner_radius;
        let opacity = self.snapshot.surface.preview_opacity();
        self.hide_tooltip();
        let Some(text) = self.text.as_mut() else {
            return;
        };
        self.preview.show(&windows, label, exe_path, scale, &color_rgb, rounding, opacity, &anchor, text);
        self.preview_anchor_slot = Some(anchor_slot);
        self.ensure_fade_timer();
        self.update_close_buttons();
    }

    fn on_preview_result(&mut self, msg: PreviewResultMsg) {
        debug_log(&format!(
            "on_preview_result rid={} current={} hovered={:?} request_slot={:?} windows={}",
            msg.request_id, self.preview_request_id, self.hovered, self.preview_request_slot, msg.windows.len()
        ));
        if msg.request_id != self.preview_request_id {
            return;
        }
        // The pointer must still be on the item that requested this preview.
        if self.hovered.is_none() || self.hovered != self.preview_request_slot {
            return;
        }
        let handles: Vec<isize> = msg.windows.iter().map(|(h, _)| *h).collect();
        if msg.windows.is_empty() {
            if self.preview.visible {
                self.hide_preview();
            }
            return;
        }
        if self.preview.matches_source(&handles) {
            self.preview.cancel_hide();
            self.ensure_fade_timer();
            return;
        }
        let Some(slot) = self.hovered else { return };
        self.show_preview_rows(msg.windows, &msg.label, &msg.exe_path, slot);
    }

    fn hide_preview(&mut self) {
        self.preview_request_id += 1;
        self.preview.hide_popup();
        self.hovered = None;
        self.update_item_targets();
        self.ensure_fade_timer();
        self.render_now();
    }

    fn hide_preview_now(&mut self) {
        self.preview_request_id += 1;
        self.preview.hide_now();
        self.hovered = None;
        self.update_item_targets();
        self.render_now();
    }

    fn on_preview_mouse(&mut self, over: bool) {
        if over {
            self.stop_timer(TIMER_PREVIEW_HIDE);
            self.preview.cancel_hide();
            self.ensure_fade_timer();
            // Row hover reveals that row's close button.
            self.update_close_buttons();
        } else if self.hovered.is_none() && self.preview.visible {
            self.stop_timer(TIMER_PREVIEW_HIDE);
            self.start_timer(TIMER_PREVIEW_HIDE, PREVIEW_HIDE_DEBOUNCE_MS);
        }
    }

    fn on_preview_click(&mut self, x: i32, y: i32) {
        if !self.preview.visible {
            return;
        }
        let row = self.preview.rows.iter().position(|r| {
            let (ax, ay, aw, ah) = r.area_rect_px;
            let (rx, ry, rw, rh) = r.row_rect_px;
            (x >= ax && x < ax + aw && y >= ay && y < ay + ah) || (x >= rx && x < rx + rw && y >= ry && y < ry + rh)
        });
        let Some(idx) = row else { return };
        let handle = self.preview.rows[idx].source_handle;
        self.hide_preview_now();
        if handle != 0 {
            activate_window(handle);
        }
    }

    fn update_close_buttons(&mut self) {
        // Note: TIMER_CLOSE_BTN_CHECK is driven by close-button leave events;
        // update_close_buttons is called directly on pointer moves over the popup.
        if !self.preview.visible || self.preview.rows.is_empty() {
            return;
        }
        let Some((x, y)) = cursor_pos() else {
            self.preview.hovered_row = -1;
            self.preview.set_close_targets(None);
            self.ensure_fade_timer();
            return;
        };
        let mut active: i32 = -1;
        let current = self.preview.hovered_row;
        if current >= 0
            && let Some(row) = self.preview.rows.get(current as usize)
            && self.preview.is_point_over_row(row, x, y)
        {
            active = current;
        }
        if active < 0 {
            for (i, row) in self.preview.rows.iter().enumerate() {
                if self.preview.is_point_over_row(row, x, y) {
                    active = i as i32;
                    break;
                }
            }
        }
        self.preview.hovered_row = active;
        let target = if active >= 0 { Some(active as usize) } else { None };
        self.preview.set_close_targets(target);
        self.ensure_fade_timer();
    }

    fn on_close_button_event(&mut self, id: usize, event: i32) {
        if !self.preview.visible {
            return;
        }
        let Some(row) = self.preview.rows.iter().find(|r| r.close_id == id) else {
            return;
        };
        let source = row.source_handle;
        if event == 1 {
            // Pointer left the close button: defer the visibility check.
            self.stop_timer(TIMER_CLOSE_BTN_CHECK);
            self.start_timer(TIMER_CLOSE_BTN_CHECK, PREVIEW_HIDE_DEBOUNCE_MS);
        } else if event == 2 {
            // Clicked: ask the window to close and refresh rows shortly after.
            close_window(source);
            self.stop_timer(TIMER_PREVIEW_CLOSE_REFRESH);
            self.start_timer(TIMER_PREVIEW_CLOSE_REFRESH, PREVIEW_CLOSE_REFRESH_MS);
        }
    }

    fn refresh_preview_after_close(&mut self) {
        if !self.preview.visible {
            return;
        }
        let exe = self.preview_exe.clone();
        let label = self.preview_label.clone();
        if exe.is_empty() {
            return;
        }
        self.preview_request_id += 1;
        let rid = self.preview_request_id;
        let hwnd = self.hwnd_isize;
        std::thread::spawn(move || {
            let windows: Vec<(isize, String)> = get_open_windows(&exe).into_iter().map(|w| (w.handle, w.title)).collect();
            let msg = Box::into_raw(Box::new(PreviewResultMsg { request_id: rid, label, exe_path: exe, windows }));
            post_ptr(hwnd, WM_APP_PREVIEW_RESULT, msg as isize);
        });
    }

    fn on_preview_refreshed(&mut self, msg: PreviewResultMsg) {
        if msg.request_id != self.preview_request_id || !self.preview.visible {
            return;
        }
        if msg.windows.is_empty() {
            self.hide_preview_now();
            return;
        }
        let Some(slot) = self.preview_anchor_slot.or(self.hovered) else {
            return;
        };
        self.preview.cancel_hide();
        self.show_preview_rows(msg.windows, &msg.label, &msg.exe_path, slot);
    }

    // ------------------------------------------------------------------
    // Tooltip helpers
    // ------------------------------------------------------------------

    fn placement_for(snapshot: &DockSnapshot, layout: &DockLayout) -> TooltipPlacement {
        crate::theme_render::resolve_tooltip_placement(layout.vertical, snapshot.model.vertical_anchor, snapshot.model.horizontal_anchor)
    }

    // ------------------------------------------------------------------
    // Click actions
    // ------------------------------------------------------------------

    fn execute_item_click(&mut self, slot: Slot) {
        match slot {
            Slot::Pinned(i) => {
                let Some(p) = self.pinned.get(i) else { return };
                let item = p.item.clone();
                let label = p.label.clone();
                match item {
                    DockItem::Program(prog) => {
                        let launch_path = prog.launch_path.clone().unwrap_or_else(|| prog.executable_path().to_string());
                        let ok = launcher::launch_program(&launch_path, &label, &prog.arguments, prog.working_directory.as_deref());
                        if !ok {
                            let (loc, _) = {
                                let core = self.core.lock().unwrap();
                                (core.loc.clone(), ())
                            };
                            let title = loc.text("dialog.programNotFound.title");
                            let message = loc.text_args(
                                "dialog.programNotFound.message",
                                &[prog.label.clone(), prog.executable_path().to_string()],
                            );
                            dialogs::warning_box(&message, &title);
                        }
                    }
                    DockItem::Folder(folder) => launcher::launch_folder(folder.folder_path(), &label),
                    DockItem::WindowsModule(module) => {
                        let _ = launcher::launch_windows_module(&module.module, &label);
                    }
                    DockItem::Settings(_) => crate::settings::open_settings(&self.app, None, Some(self.dock_id)),
                    DockItem::Separator(_) => {}
                }
            }
            Slot::Running(i) => {
                let Some(app) = self.running.get(i) else { return };
                let exe = app.exe_path.clone();
                let windows = get_open_windows(&exe);
                if windows.len() == 1 {
                    self.preview_request_id += 1;
                    self.preview.hide_now();
                    self.hovered = None;
                    self.update_item_targets();
                    activate_window(windows[0].handle);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Context menu
    // ------------------------------------------------------------------

    fn open_context_menu(&mut self) {
        let Some((cx, cy)) = cursor_pos() else { return };
        self.wake_discreet();
        self.hide_tooltip();
        self.hide_preview_now();

        let hit = self.hit_test_cursor().cloned();
        let slot_context = hit.as_ref().and_then(|it| match it.kind {
            LayoutKind::Button => it.slot,
            LayoutKind::Separator { .. } => it.slot,
        });
        let is_separator_ctx = slot_context.map(|s| matches!(s, Slot::Pinned(i) if self.pinned.get(i).map(|p| p.item.is_separator()).unwrap_or(false))).unwrap_or(false);
        let insert_index = self
            .cursor_bar_local()
            .map(|pos| self.model_insert_index(insertion_index(&self.layout, pos, None)))
            .unwrap_or(usize::MAX);

        let entries = self.build_context_menu(slot_context, is_separator_ctx, insert_index);
        let scale = self.scale;
        let created = match self.text.as_ref() {
            Some(text) => MenuWindow::create(entries, scale, text, self.hwnd_isize),
            None => None,
        };
        let Some(mut main) = created else {
            return;
        };
        let work = work_area_for_point(cx, cy);
        main.place(cx, cy, work);
        let colors = self.snapshot.popup.menu.clone();
        let tint = self.tint_rgb();
        if let Some(text) = self.text.as_mut() {
            main.render(&colors, &mut self.icons, text, tint);
        }
        let Some(hook) = MouseClickObserver::try_create(self.hwnd_isize) else {
            main.hide();
            return;
        };
        self.menu = Some(OpenMenu {
            main,
            submenu: None,
            submenu_parent_row: None,
            hook,
        });
    }

    fn build_context_menu(&self, context: Option<Slot>, is_separator: bool, insert_index: usize) -> Vec<MenuEntry> {
        let loc = &self.snapshot.loc;
        let mut entries: Vec<MenuEntry> = Vec::new();
        let t = |key: &str, fallback: &str| loc.text_or(key, fallback);

        if let Some(slot) = context {
            match slot {
                Slot::Pinned(i) => {
                    let Some(p) = self.pinned.get(i) else { return entries };
                    if is_separator {
                        entries.push(MenuEntry::danger(
                            t("contextMenu.removeSeparator", "Remove this separator"),
                            Some(glyphs::REMOVE),
                            MenuAction::RemoveSeparatorPinned(i),
                        ));
                        entries.push(MenuEntry::separator());
                    } else {
                        let subtitle = match &p.item {
                            DockItem::Program(prog) => {
                                let file = std::path::Path::new(prog.executable_path())
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                if p.running {
                                    Some(format!("{} · {}", t("contextMenu.runningProgram", "Running"), file))
                                } else {
                                    Some(file)
                                }
                            }
                            DockItem::Folder(folder) => Some(folder.folder_path().to_string()),
                            _ => None,
                        };
                        entries.push(MenuEntry::header(p.label.clone(), subtitle, p.icon.clone()));
                        let is_trash = matches!(&p.item, DockItem::WindowsModule(m) if m.module == "trash");
                        if is_trash {
                            entries.push(MenuEntry::danger(
                                t("contextMenu.emptyRecycleBin", "Empty Recycle Bin"),
                                Some(glyphs::EMPTY_TRASH),
                                MenuAction::EmptyRecycleBin,
                            ));
                            entries.push(MenuEntry::separator());
                        }
                        let is_program = matches!(p.item, DockItem::Program(_));
                        if is_program && p.running {
                            entries.push(MenuEntry::item(
                                t("contextMenu.newWindow", "New window"),
                                Some(glyphs::LAUNCH),
                                MenuAction::LaunchPinned(i),
                            ));
                        }
                        if p.item.can_edit() {
                            entries.push(MenuEntry::item(t("contextMenu.rename", "Rename..."), Some(glyphs::RENAME), MenuAction::RenamePinned(i)));
                            entries.push(MenuEntry::item(
                                t("contextMenu.changeTarget", "Change location..."),
                                Some(glyphs::RETARGET),
                                MenuAction::RetargetPinned(i),
                            ));
                            entries.push(MenuEntry::item(
                                t("contextMenu.openLocation", "Open file location"),
                                Some(glyphs::OPEN_LOCATION),
                                MenuAction::OpenLocationPinned(i),
                            ));
                        }
                        entries.push(MenuEntry::item(
                            t("contextMenu.addSeparatorAfter", "Add a separator after"),
                            Some(glyphs::SEPARATOR),
                            MenuAction::AddSeparatorAfterPinned(i),
                        ));
                        if is_program && p.running && p.item.executable_path().is_some() {
                            entries.push(MenuEntry::danger(
                                t("contextMenu.closeAll", "Close all windows"),
                                Some(glyphs::CLOSE_WINDOWS),
                                MenuAction::CloseAllPinned(i),
                            ));
                        }
                        if p.item.can_remove() {
                            entries.push(MenuEntry::danger(
                                t("contextMenu.removeItem", "Remove from dock"),
                                Some(glyphs::REMOVE),
                                MenuAction::RemovePinned(i),
                            ));
                        }
                        entries.push(MenuEntry::separator());
                    }
                }
                Slot::Running(i) => {
                    let Some(app) = self.running.get(i) else { return entries };
                    entries.push(MenuEntry::header(
                        app.label.clone(),
                        Some(t("contextMenu.running", "Running, not pinned")),
                        app.icon.clone(),
                    ));
                    entries.push(MenuEntry::item(t("contextMenu.pin", "Pin to dock"), Some(glyphs::PIN), MenuAction::PinRunning(i)));
                    entries.push(MenuEntry::item(t("contextMenu.newWindow", "New window"), Some(glyphs::LAUNCH), MenuAction::LaunchRunning(i)));
                    entries.push(MenuEntry::danger(
                        t("contextMenu.closeAll", "Close all windows"),
                        Some(glyphs::CLOSE_WINDOWS),
                        MenuAction::CloseAllRunning(i),
                    ));
                    entries.push(MenuEntry::separator());
                }
            }
        }

        let include_exit = context.is_none();
        entries.push(MenuEntry::item(t("contextMenu.addProgram", "Add a program..."), Some(glyphs::ADD_PROGRAM), MenuAction::AddProgram));
        entries.push(MenuEntry::item(t("contextMenu.addFolder", "Add a folder..."), Some(glyphs::ADD_FOLDER), MenuAction::AddFolder));
        entries.push(MenuEntry::item(
            t("contextMenu.addSeparatorHere", "Add a separator here"),
            Some(glyphs::SEPARATOR),
            MenuAction::AddSeparatorAt(insert_index),
        ));
        entries.push(MenuEntry::separator());

        // Theme submenu: every installed theme, the active one checked.
        let themes: Vec<(String, String, bool)> = {
            let core = self.core.lock().unwrap();
            let active_id = core.active_theme().id().to_string();
            core.themes
                .themes()
                .iter()
                .map(|th| (th.id().to_string(), th.name().to_string(), th.id().eq_ignore_ascii_case(&active_id)))
                .collect()
        };
        let mut theme_children: Vec<MenuEntry> = themes
            .into_iter()
            .map(|(id, name, active)| MenuEntry::radio(name, active, MenuAction::SetTheme(id)))
            .collect();
        theme_children.push(MenuEntry::separator());
        theme_children.push(MenuEntry::item(
            t("contextMenu.manageThemes", "Manage themes..."),
            Some(glyphs::SETTINGS),
            MenuAction::ManageThemes,
        ));
        entries.push(MenuEntry::submenu(t("contextMenu.theme", "Theme"), Some(glyphs::THEME), theme_children));
        entries.push(MenuEntry::item(
            if self.snapshot.model.icons_locked {
                t("contextMenu.unlockIcons", "Unlock icons (move with the mouse)")
            } else {
                t("contextMenu.lockIcons", "Lock icons")
            },
            Some(if self.snapshot.model.icons_locked { glyphs::UNLOCK } else { glyphs::LOCK }),
            MenuAction::ToggleLock,
        ));
        entries.push(MenuEntry::separator());
        entries.push(MenuEntry::item(t("contextMenu.settings", "Settings..."), Some(glyphs::SETTINGS), MenuAction::OpenSettings));
        if include_exit {
            entries.push(MenuEntry::item(t("contextMenu.exit", "Quit Cedro Dock"), Some(glyphs::EXIT), MenuAction::Exit));
        }
        entries
    }

    fn close_menu(&mut self) {
        if let Some(mut menu) = self.menu.take() {
            if let Some(sub) = menu.submenu.as_mut() {
                sub.hide();
            }
            menu.main.hide();
            // `hook` is dropped here, unhooking the low-level mouse observer.
            drop(menu.hook);
            self.render_now();
        }
    }

    fn render_menu_windows(&mut self) {
        let colors = self.snapshot.popup.menu.clone();
        let tint = self.tint_rgb();
        if let Some(menu) = self.menu.as_mut() {
            // Split borrows: render main and submenu with independent fields.
            if let Some(text) = self.text.as_mut() {
                menu.main.render(&colors, &mut self.icons, text, tint);
                if let Some(sub) = menu.submenu.as_mut() {
                    sub.render(&colors, &mut self.icons, text, tint);
                }
            }
        }
    }

    fn on_menu_pointer(&mut self, x: i32, y: i32) {
        // Determine which window the pointer is over.
        let over_sub = self.menu.as_ref().map(|m| m.submenu.as_ref().map(|s| s.contains_screen_point(x, y)).unwrap_or(false)).unwrap_or(false);
        let mut changed = false;
        let mut open_submenu_for: Option<usize> = None;
        let mut close_submenu = false;

        if over_sub {
            if let Some(menu) = self.menu.as_mut()
                && let Some(sub) = menu.submenu.as_mut()
            {
                let row = sub.row_at(x, y);
                if sub.hovered != row {
                    sub.hovered = row;
                    changed = true;
                }
            }
        } else if let Some(menu) = self.menu.as_mut() {
            let row = menu.main.row_at(x, y);
            if menu.main.hovered != row {
                menu.main.hovered = row;
                changed = true;
            }
            match row {
                Some(r) if menu.main.row_has_submenu(r) => {
                    if menu.submenu_parent_row != Some(r) || menu.submenu.is_none() {
                        open_submenu_for = Some(r);
                    }
                }
                _ => {
                    if menu.submenu.is_some() {
                        close_submenu = true;
                    }
                }
            }
        }
        if close_submenu {
            if let Some(menu) = self.menu.as_mut() {
                if let Some(sub) = menu.submenu.as_mut() {
                    sub.hide();
                }
                menu.submenu = None;
                menu.submenu_parent_row = None;
                changed = true;
            }
        }
        if let Some(row_idx) = open_submenu_for {
            self.open_submenu(row_idx, x, y);
            changed = true;
        }
        if changed {
            self.render_menu_windows();
        }
    }

    fn open_submenu(&mut self, row_idx: usize, cursor_x: i32, cursor_y: i32) {
        let (children, scale, geometry) = {
            let Some(menu) = self.menu.as_ref() else { return };
            let Some(row) = menu.main.rows.get(row_idx) else { return };
            let Some(children) = row.submenu.clone() else { return };
            (children, menu.main.scale, (menu.main.frame_x, menu.main.frame_y, menu.main.frame_w, row.y))
        };
        let created = match self.text.as_ref() {
            Some(text) => MenuWindow::create(children, scale, text, self.hwnd_isize),
            None => None,
        };
        let Some(mut sub) = created else { return };
        let s = scale as f32;
        let (parent_left, parent_top, parent_w, row_y) = geometry;
        let parent_right = parent_left + (parent_w * s).ceil() as i32;
        let work = work_area_for_point(cursor_x, cursor_y);
        // Preferred: to the right of the parent frame, aligned with the row.
        let sub_w_px = (sub.frame_w * s).ceil() as i32;
        let mut sub_x = parent_right + 2;
        if let Some(w) = work
            && sub_x + sub_w_px > w.max_x() as i32 - 4
        {
            sub_x = parent_left - sub_w_px - 2;
        }
        let sub_y = parent_top + ((row_y - 5.0) * s).round() as i32;
        sub.place(sub_x, sub_y, work);
        if let Some(menu) = self.menu.as_mut() {
            if let Some(old) = menu.submenu.as_mut() {
                old.hide();
            }
            menu.submenu = Some(sub);
            menu.submenu_parent_row = Some(row_idx);
        }
    }

    fn on_menu_click(&mut self, x: i32, y: i32) {
        // Submenu first (it is drawn above the main menu).
        let mut action: Option<MenuAction> = None;
        let mut keep_open = false;
        if let Some(menu) = self.menu.as_ref() {
            if let Some(sub) = menu.submenu.as_ref()
                && sub.contains_screen_point(x, y)
            {
                if let Some(row) = sub.row_at(x, y) {
                    action = sub.row_action(row);
                }
            } else if menu.main.contains_screen_point(x, y) {
                if let Some(row) = menu.main.row_at(x, y) {
                    if menu.main.row_has_submenu(row) {
                        keep_open = true;
                    } else {
                        action = menu.main.row_action(row);
                    }
                }
            }
        }
        if keep_open {
            self.on_menu_pointer(x, y);
            return;
        }
        if let Some(action) = action {
            self.close_menu();
            self.execute_menu_action(action);
        }
    }

    fn on_menu_outside_click(&mut self, x: i32, y: i32) {
        let inside = self
            .menu
            .as_ref()
            .map(|m| {
                m.main.contains_screen_point(x, y) || m.submenu.as_ref().map(|s| s.contains_screen_point(x, y)).unwrap_or(false)
            })
            .unwrap_or(false);
        if !inside {
            self.close_menu();
        }
    }

    fn execute_menu_action(&mut self, action: MenuAction) {
        self.wake_discreet();
        match action {
            MenuAction::LaunchPinned(i) => self.execute_item_click(Slot::Pinned(i)),
            MenuAction::LaunchRunning(i) => {
                if let Some(app) = self.running.get(i).cloned() {
                    let _ = launcher::launch_program(&app.exe_path, &app.label, "", None);
                }
            }
            MenuAction::RenamePinned(i) => self.rename_pinned(i),
            MenuAction::RetargetPinned(i) => self.retarget_pinned(i),
            MenuAction::OpenLocationPinned(i) => {
                if let Some(p) = self.pinned.get(i) {
                    match &p.item {
                        DockItem::Program(prog) => launcher::reveal_path_in_explorer(prog.executable_path()),
                        DockItem::Folder(folder) => launcher::reveal_path_in_explorer(folder.folder_path()),
                        _ => {}
                    }
                }
            }
            MenuAction::AddSeparatorAfterPinned(i) => {
                let model_index = self.pinned.get(i).map(|p| p.model_index);
                if let Some(mi) = model_index {
                    let dock_id = self.dock_id;
                    self.mutate_core(|core| core.insert_item(dock_id, mi + 1, DockItem::Separator(Default::default())));
                }
            }
            MenuAction::CloseAllPinned(i) => {
                if let Some(exe) = self.pinned.get(i).and_then(|p| p.item.executable_path().map(str::to_string)) {
                    std::thread::spawn(move || {
                        for w in get_open_windows(&exe) {
                            close_window(w.handle);
                        }
                    });
                }
            }
            MenuAction::RemovePinned(i) => {
                if let Some(mi) = self.pinned.get(i).map(|p| p.model_index) {
                    let dock_id = self.dock_id;
                    self.mutate_core(|core| {
                        core.remove_item(dock_id, mi);
                    });
                }
            }
            MenuAction::RemoveSeparatorPinned(i) => {
                if let Some(mi) = self.pinned.get(i).map(|p| p.model_index) {
                    let dock_id = self.dock_id;
                    self.mutate_core(|core| {
                        core.remove_item(dock_id, mi);
                    });
                }
            }
            MenuAction::EmptyRecycleBin => {
                let poll_now = self.recycle_poll_now.clone();
                std::thread::spawn(move || {
                    if let Err(e) = launcher::empty_recycle_bin() {
                        debug_log(&format!("empty_recycle_bin failed: {e}"));
                    }
                    // Refresh the icon immediately instead of waiting for the periodic poll.
                    poll_now.store(true, Ordering::SeqCst);
                });
            }
            MenuAction::PinRunning(i) => {
                if let Some(app) = self.running.get(i).cloned() {
                    let dock_id = self.dock_id;
                    self.mutate_core(|core| {
                        core.add_item(dock_id, DockItem::Program(ProgramItem::new(app.label.clone(), app.exe_path.clone())));
                    });
                }
            }
            MenuAction::CloseAllRunning(i) => {
                if let Some(app) = self.running.get(i).cloned() {
                    std::thread::spawn(move || {
                        for w in get_open_windows(&app.exe_path) {
                            close_window(w.handle);
                        }
                    });
                }
            }
            MenuAction::AddProgram => self.add_program_via_picker(),
            MenuAction::AddFolder => self.add_folder_via_picker(),
            MenuAction::AddSeparatorAt(index) => {
                let dock_id = self.dock_id;
                self.mutate_core(|core| {
                    if index == usize::MAX {
                        core.add_item(dock_id, DockItem::Separator(Default::default()));
                    } else {
                        core.insert_item(dock_id, index, DockItem::Separator(Default::default()));
                    }
                });
            }
            MenuAction::SetTheme(id) => {
                self.mutate_core(|core| {
                    core.set_active_theme(&id);
                });
            }
            MenuAction::ManageThemes => {
                crate::settings::open_settings(&self.app, Some(crate::settings::PAGE_THEMES), Some(self.dock_id))
            }
            MenuAction::ToggleLock => {
                let locked = self.snapshot.model.icons_locked;
                let dock_id = self.dock_id;
                self.mutate_core(|core| core.set_icons_locked(dock_id, !locked));
            }
            MenuAction::OpenSettings => crate::settings::open_settings(&self.app, None, Some(self.dock_id)),
            MenuAction::Exit => {
                self.request_exit();
            }
        }
    }

    fn mutate_core<F: FnOnce(&mut AppCore)>(&mut self, f: F) {
        {
            let mut core = self.core.lock().unwrap();
            f(&mut core);
        }
        self.refresh_from_core(false);
        crate::settings::notify_state_changed(&self.app, &self.core);
        // Theme updates are shared; keep the other dock windows in sync.
        post_local_refresh_except(Some(self.hwnd_isize));
    }

    fn rename_pinned(&mut self, visual_index: usize) {
        let Some(p) = self.pinned.get(visual_index) else { return };
        if !p.item.can_edit() {
            return;
        }
        let (title, message, ok, cancel) = {
            let core = self.core.lock().unwrap();
            (
                core.loc.text("dialog.rename.title"),
                core.loc.text("dialog.rename.message"),
                core.loc.text("dialog.ok"),
                core.loc.text("dialog.cancel"),
            )
        };
        let initial = p.item.label().to_string();
        if let Some(new_label) = dialogs::prompt_text(&title, &message, &initial, &ok, &cancel, true, true) {
            let trimmed = new_label.trim().to_string();
            if !trimmed.is_empty() {
                let model_index = self.pinned[visual_index].model_index;
                let dock_id = self.dock_id;
                self.mutate_core(|core| {
                    if let Some(dock) = core.dock_mut(dock_id)
                        && let Some(item) = dock.items.get_mut(model_index)
                    {
                        item.set_label(&trimmed);
                    }
                    core.save_item_changes();
                });
            }
        }
    }

    fn retarget_pinned(&mut self, visual_index: usize) {
        let Some(p) = self.pinned.get(visual_index) else { return };
        if !p.item.can_edit() {
            return;
        }
        let is_folder = p.item.is_folder();
        let current_path = p.item.path().to_string();
        let model_index = p.model_index;
        let mut dialog = rfd::FileDialog::new();
        if is_folder {
            let dir = if std::path::Path::new(&current_path).is_dir() {
                current_path.clone()
            } else {
                std::path::Path::new(&current_path).parent().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
            };
            if !dir.is_empty() {
                dialog = dialog.set_directory(&dir);
            }
            if let Some(folder) = dialog.pick_folder() {
                let new_path = folder.to_string_lossy().to_string();
                let dock_id = self.dock_id;
                self.mutate_core(|core| {
                    if let Some(dock) = core.dock_mut(dock_id)
                        && let Some(item) = dock.items.get_mut(model_index)
                    {
                        item.set_path(&new_path);
                    }
                    core.save_item_changes();
                });
            }
        } else {
            if let Some(parent) = std::path::Path::new(&current_path).parent() {
                dialog = dialog.set_directory(parent);
            }
            dialog = dialog.add_filter("Executable", &["exe"]);
            if let Some(file) = dialog.pick_file() {
                let new_path = file.to_string_lossy().to_string();
                let sel = crate::program_resolver::resolve(&new_path);
                let dock_id = self.dock_id;
                self.mutate_core(|core| {
                    if let Some(dock) = core.dock_mut(dock_id)
                        && let Some(DockItem::Program(prog)) = dock.items.get_mut(model_index)
                    {
                        prog.path = sel.executable_path.clone();
                        prog.arguments.clear();
                        prog.working_directory = None;
                        prog.launch_path = None;
                    }
                    core.save_item_changes();
                });
            }
        }
    }

    fn add_program_via_picker(&mut self) {
        let picked = rfd::FileDialog::new().add_filter("Executable", &["exe"]).pick_file();
        if let Some(file) = picked {
            let path = file.to_string_lossy().to_string();
            let sel = crate::program_resolver::resolve(&path);
            let exe = sel.executable_path.clone();
            let label = sel.label.clone();
            let dock_id = self.dock_id;
            self.mutate_core(|core| core.add_item(dock_id, DockItem::Program(ProgramItem::new(label, exe))));
        }
    }

    fn add_folder_via_picker(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let path = folder.to_string_lossy().to_string();
            let label = folder_label(&path);
            let dock_id = self.dock_id;
            self.mutate_core(|core| core.add_item(dock_id, DockItem::Folder(FolderItem::new(label, path))));
        }
    }

    fn request_exit(&mut self) {
        if self.exited {
            return;
        }
        self.exited = true;
        // Let the coordinator shut every dock down after this message returns.
        post_host_exit();
    }

    pub fn shutdown(&mut self) {
        self.watcher_stop.store(true, Ordering::SeqCst);
        self.close_menu();
        self.hide_tooltip();
        self.preview.hide_now();
        if self.timers.discreet {
            self.stop_timer(TIMER_DISCREET);
            self.timers.discreet = false;
        }
        unsafe {
            // Do not route synchronous destroy messages back into this &mut DockUi.
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }

    // ------------------------------------------------------------------
    // Drag & drop of files/folders onto the dock
    // ------------------------------------------------------------------

    fn on_drop_files(&mut self, hdrop: HDROP) {
        unsafe {
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            let mut paths: Vec<String> = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let written = DragQueryFileW(hdrop, i, Some(&mut buf));
                if written > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..written as usize]));
                }
            }
            DragFinish(hdrop);
            if paths.is_empty() {
                return;
            }
            let pos = self.cursor_bar_local().unwrap_or((0.0, 0.0));
            let index = self.model_insert_index(insertion_index(&self.layout, pos, None));
            self.add_dropped_paths(&paths, index);
        }
    }

    fn add_dropped_paths(&mut self, paths: &[String], index: usize) {
        let mut new_items: Vec<DockItem> = Vec::new();
        for raw in paths {
            if std::path::Path::new(raw).is_dir() {
                let label = folder_label(raw);
                new_items.push(DockItem::Folder(FolderItem::new(label, raw.clone())));
                continue;
            }
            let Some(shortcut) = crate::win32::shortcut::resolve(raw) else {
                continue;
            };
            let sel = crate::program_resolver::resolve(&shortcut.executable_path);
            let is_lnk = raw.to_ascii_lowercase().ends_with(".lnk");
            let label = if is_lnk {
                std::path::Path::new(raw)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| sel.label.clone())
            } else {
                sel.label.clone()
            };
            let mut prog = ProgramItem::new(label, sel.executable_path.clone());
            prog.arguments = shortcut.arguments;
            prog.working_directory = shortcut.working_directory;
            prog.launch_path = if is_lnk { Some(shortcut.executable_path) } else { None };
            new_items.push(DockItem::Program(prog));
        }
        if new_items.is_empty() {
            return;
        }
        let added = new_items.len();
        let dock_id = self.dock_id;
        self.mutate_core(|core| {
            let mut at = index;
            for item in new_items {
                if at == usize::MAX {
                    core.add_item(dock_id, item);
                } else {
                    core.insert_item(dock_id, at, item);
                    at += 1;
                }
            }
            let _ = added;
        });
    }

    // ------------------------------------------------------------------
    // Watcher result
    // ------------------------------------------------------------------

    fn on_watcher_result(&mut self, result: WatcherResult) {
        // Recycle Bin module icon follows the shell's empty/full state.
        let recycle_changed = result.recycle_bin_empty != self.recycle_bin_empty;
        if recycle_changed {
            self.recycle_bin_empty = result.recycle_bin_empty;
        }
        // Pinned program indicators.
        let now = Instant::now();
        for slot in self.pinned.iter_mut() {
            if let Some(exe) = slot.item.executable_path() {
                let running = result.running_pinned.iter().any(|p| p.eq_ignore_ascii_case(exe));
                if running != slot.running {
                    slot.running = running;
                    slot.indicator_anim.set_target(if running { 1.0 } else { 0.0 }, 250.0, Easing::Linear, now);
                }
            }
        }
        let mut layout_changed = false;
        if !self.snapshot.model.show_unpinned_running_apps {
            if !self.running.is_empty() {
                self.running.clear();
                layout_changed = true;
            }
        } else {
            let pinned_paths: Vec<String> = self
                .snapshot
                .model
                .items
                .iter()
                .filter_map(|it| it.executable_path().map(str::to_string))
                .collect();
            // Group taskbar windows by executable path (first occurrence order).
            let mut desired: Vec<(String, isize)> = Vec::new();
            for w in &result.taskbar {
                if is_pinned_exe(&w.executable_path, &pinned_paths) {
                    continue;
                }
                if !desired.iter().any(|(exe, _)| exe.eq_ignore_ascii_case(&w.executable_path)) {
                    desired.push((w.executable_path.clone(), w.handle));
                }
            }
            let before = self.running.len();
            self.running.retain(|a| desired.iter().any(|(exe, _)| exe.eq_ignore_ascii_case(&a.exe_path)));
            if self.running.len() != before {
                layout_changed = true;
            }
            for (exe, handle) in &desired {
                if self.running.iter().any(|a| a.exe_path.eq_ignore_ascii_case(exe)) {
                    continue;
                }
                let label = exe_stem(exe);
                self.running.push(RunningApp {
                    exe_path: exe.clone(),
                    label,
                    window_handle: *handle,
                    scale_anim: AnimValue::new(1.0),
                    icon: None,
                });
                layout_changed = true;
            }
        }

        if layout_changed {
            self.hide_preview();
            let old_bar_pos = self.bar_pos_px();
            self.relayout(false, old_bar_pos);
            self.update_icon_refs();
            self.ensure_icons();
            if let Some(Slot::Running(i)) = self.hovered
                && i >= self.running.len()
            {
                self.hovered = None;
            }
            self.update_item_targets();
            self.render_now();
        } else if recycle_changed {
            self.update_icon_refs();
            self.render_now();
        } else {
            self.ensure_animation_timer();
        }
    }

    // ------------------------------------------------------------------
    // Discreet mode
    // ------------------------------------------------------------------

    fn wake_discreet(&mut self) {
        self.discreet_state.reset();
        if self.discreet_idle {
            self.discreet_idle = false;
            let now = Instant::now();
            self.bar_scale.set_target(1.0, 350.0, Easing::BackOut, now);
            self.bar_opacity.set_target(1.0, 300.0, Easing::CubicOut, now);
            self.ensure_animation_timer();
            self.render_now();
        }
    }

    fn on_discreet_tick(&mut self) {
        if !self.snapshot.model.discreet_mode {
            return;
        }
        let Some((cx, cy)) = cursor_pos() else { return };
        let interacting = self.discreet_interacting(cx, cy);
        let delay = self.snapshot.model.discreet_mode_delay.clamp(0, 1000) as i64;
        let idle = self.discreet_state.update(true, interacting, delay, Instant::now());
        if idle != self.discreet_idle {
            self.discreet_idle = idle;
            let now = Instant::now();
            if idle {
                self.hide_tooltip();
                self.hide_preview();
            }
            let opacity_target = if idle {
                self.snapshot.model.discreet_mode_opacity.clamp(15, 50) as f64 / 100.0
            } else {
                1.0
            };
            let scale_target = if idle { 0.96 } else { 1.0 };
            self.bar_scale.set_target(scale_target, 350.0, Easing::BackOut, now);
            self.bar_opacity.set_target(opacity_target, 300.0, Easing::CubicOut, now);
            self.ensure_animation_timer();
        }
    }

    fn discreet_interacting(&self, cx: i32, cy: i32) -> bool {
        const PADDING: i32 = 24;
        let near_dock = window_rect(self.hwnd)
            .map(|r| cx >= r.left - PADDING && cx <= r.right + PADDING && cy >= r.top - PADDING && cy <= r.bottom + PADDING)
            .unwrap_or(false);
        near_dock
            || self.preview.is_point_over(cx, cy)
            || crate::settings::is_open(&self.app)
            || self.menu.is_some()
            || self.drag.active
            || self.pressed.is_some()
    }

    // ------------------------------------------------------------------
    // Window messages
    // ------------------------------------------------------------------

    pub fn handle_message(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_APP_REFRESH => {
                    // Posted after another process changed config.json: reload the
                    // shared core from disk, then rebuild.
                    {
                        let mut core = self.core.lock().unwrap();
                        core.reload_from_disk();
                    }
                    self.refresh_from_core(false);
                    LRESULT(0)
                }
                WM_APP_REFRESH_LOCAL => {
                    // Another dock mutated shared state (e.g. the active theme) in
                    // the shared in-memory core: rebuild from it without disk I/O.
                    self.refresh_from_core(false);
                    LRESULT(0)
                }
                WM_APP_WAKE => {
                    self.wake_discreet();
                    LRESULT(0)
                }
                WM_APP_WATCHER => {
                    let ptr = lparam.0 as *mut WatcherResult;
                    if !ptr.is_null() {
                        let result = *Box::from_raw(ptr);
                        self.on_watcher_result(result);
                    }
                    LRESULT(0)
                }
                WM_APP_ICON_READY => {
                    let ptr = lparam.0 as *mut IconReadyMsg;
                    if !ptr.is_null() {
                        let msg = Box::from_raw(ptr);
                        self.pending_extracts.remove(&msg.prefix);
                        self.icons.invalidate_prefix(&msg.prefix);
                        self.update_icon_refs();
                        if msg.cached {
                            self.ensure_icons();
                        }
                        self.show_preview_invalidated();
                        self.render_now();
                    }
                    LRESULT(0)
                }
                WM_APP_PREVIEW_RESULT => {
                    let ptr = lparam.0 as *mut PreviewResultMsg;
                    if !ptr.is_null() {
                        let msg = *Box::from_raw(ptr);
                        if msg.windows.is_empty() && self.preview.visible && self.preview_request_id == msg.request_id && self.hovered.is_none() {
                            // Row refresh after a close: the last window closed.
                            self.on_preview_refreshed(msg);
                        } else if self.preview.visible && self.hovered.is_none() {
                            self.on_preview_refreshed(msg);
                        } else {
                            self.on_preview_result(msg);
                        }
                    }
                    LRESULT(0)
                }
                WM_APP_MENU_OUTSIDE_CLICK => {
                    let (x, y) = lparam_xy(lparam);
                    self.on_menu_outside_click(x, y);
                    LRESULT(0)
                }
                WM_APP_MENU_POINTER => {
                    let (x, y) = lparam_xy(lparam);
                    self.on_menu_pointer(x, y);
                    LRESULT(0)
                }
                WM_APP_MENU_CLICK => {
                    let (x, y) = lparam_xy(lparam);
                    self.on_menu_click(x, y);
                    LRESULT(0)
                }
                WM_APP_PREVIEW_MOUSE => {
                    self.on_preview_mouse(wparam.0 != 0);
                    LRESULT(0)
                }
                WM_APP_PREVIEW_CLICK => {
                    let (x, y) = lparam_xy(lparam);
                    self.on_preview_click(x, y);
                    LRESULT(0)
                }
                WM_APP_CLOSE_BTN => {
                    self.on_close_button_event(wparam.0, lparam.0 as i32);
                    LRESULT(0)
                }
                WM_APP_SETTINGS_CLOSED => {
                    self.wake_discreet();
                    LRESULT(0)
                }
                WM_APP_EXIT => {
                    self.request_exit();
                    LRESULT(0)
                }
                WM_TIMER => {
                    self.on_timer(wparam.0);
                    LRESULT(0)
                }
                WM_MOUSEMOVE => {
                    self.on_mouse_move();
                    LRESULT(0)
                }
                WM_MOUSELEAVE_MSG => {
                    self.mouse_in_window = false;
                    self.on_cursor_left_dock();
                    LRESULT(0)
                }
                WM_LBUTTONDOWN => {
                    self.wake_discreet();
                    self.on_lbutton_down();
                    LRESULT(0)
                }
                WM_LBUTTONUP => {
                    self.on_lbutton_up();
                    LRESULT(0)
                }
                WM_RBUTTONUP => {
                    self.open_context_menu();
                    LRESULT(0)
                }
                WM_CONTEXTMENU => {
                    // DefWindowProc may synthesize WM_CONTEXTMENU after a
                    // right-click; only open if no menu was already opened.
                    if self.menu.is_none() {
                        self.open_context_menu();
                    }
                    LRESULT(0)
                }
                WM_DROPFILES => {
                    self.on_drop_files(HDROP(wparam.0 as *mut core::ffi::c_void));
                    LRESULT(0)
                }
                WM_SETCURSOR => {
                    let hand = self.drag.active || self.slot_at_cursor().is_some() || self.pressed.is_some();
                    SetCursor(Some(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).unwrap_or_default()));
                    LRESULT(1)
                }
                WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
                WM_ERASEBKGND => LRESULT(1),
                WM_PAINT => {
                    let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
                    let _ = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
                    let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_EXITSIZEMOVE => {
                    self.on_exit_size_move();
                    LRESULT(0)
                }
                WM_DPICHANGED => {
                    self.on_dpi_changed(wparam, lparam);
                    LRESULT(0)
                }
                WM_SYSCOMMAND => {
                    // Block explicit minimize (SC_MINIMIZE) as defense in depth.
                    if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize {
                        return LRESULT(0);
                    }
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
                WM_SIZE => {
                    if wparam.0 as u32 == SIZE_MINIMIZED {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    fn show_preview_invalidated(&mut self) {
        // Icons appear asynchronously; nothing to do for a visible preview
        // (titles/thumbnails come from the source windows, not icons).
    }

    fn on_timer(&mut self, id: usize) {
        match id {
            TIMER_ANIMATION => {
                let now = Instant::now();
                let mut animating = false;
                for p in self.pinned.iter_mut() {
                    animating |= p.scale_anim.tick(now);
                    animating |= p.indicator_anim.tick(now);
                }
                for r in self.running.iter_mut() {
                    animating |= r.scale_anim.tick(now);
                }
                animating |= self.bar_opacity.tick(now);
                animating |= self.bar_scale.tick(now);
                if !animating {
                    self.stop_timer(TIMER_ANIMATION);
                    self.timers.animation = false;
                }
                self.render_now();
            }
            TIMER_TOOLTIP => {
                self.stop_timer(TIMER_TOOLTIP);
                self.show_tooltip_for_hovered();
            }
            TIMER_PREVIEW_HIDE => {
                self.stop_timer(TIMER_PREVIEW_HIDE);
                let over = cursor_pos().map(|(x, y)| self.preview.is_point_over(x, y)).unwrap_or(false);
                if over {
                    self.start_timer(TIMER_PREVIEW_HIDE, PREVIEW_HIDE_DEBOUNCE_MS);
                } else {
                    self.hide_preview();
                }
            }
            TIMER_PREVIEW_CLOSE_REFRESH => {
                self.stop_timer(TIMER_PREVIEW_CLOSE_REFRESH);
                self.refresh_preview_after_close();
            }
            TIMER_PREVIEW_FADE => {
                let busy = self.preview.tick_fade(PREVIEW_FADE_TICK_MS as f64);
                if !busy {
                    self.stop_timer(TIMER_PREVIEW_FADE);
                    self.timers.fade = false;
                }
            }
            TIMER_DISCREET => self.on_discreet_tick(),
            TIMER_CLOSE_BTN_CHECK => {
                self.stop_timer(TIMER_CLOSE_BTN_CHECK);
                self.update_close_buttons();
            }
            _ => {}
        }
    }

    fn on_mouse_move(&mut self) {
        debug_log(&format!("WM_MOUSEMOVE cursor={:?} local={:?} hit={:?} hovered={:?}", cursor_pos(), self.cursor_bar_local(), self.slot_at_cursor(), self.hovered));
        if self.window_drag.is_some() {
            self.update_drag_window();
            return;
        }
        if !self.mouse_in_window {
            self.mouse_in_window = true;
            unsafe {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
        }
        // Active drag-reorder takes precedence.
        if self.drag.armed && self.drag.active {
            self.update_drag();
            return;
        }
        if self.drag.armed && !self.drag.active {
            // Check the drag threshold while the button is held.
            if unsafe { GetKeyState(VK_LBUTTON.0 as i32) } < 0 {
                if let Some((x, y)) = self.cursor_bar_local() {
                    let dx = (x - self.drag.start.0).abs();
                    let dy = (y - self.drag.start.1).abs();
                    if dx >= 6.0 || dy >= 6.0 {
                        self.drag.active = true;
                        self.hide_preview_now();
                        self.hide_tooltip();
                        self.update_drag();
                        return;
                    }
                }
            }
        }
        let hit = self.slot_at_cursor();
        self.on_hover_changed(hit);
    }

    fn on_cursor_left_dock(&mut self) {
        if self.drag.active || self.window_drag.is_some() {
            return;
        }
        if self.pressed.is_some() {
            // Pointer capture keeps the press alive until release.
            return;
        }
        self.on_hover_changed(None);
    }

    fn on_lbutton_down(&mut self) {
        self.close_menu();
        let Some((cx, cy)) = cursor_pos() else { return };
        let (bx, by) = self.bar_origin_px();
        let lx = (cx as f64 - bx) / self.scale;
        let ly = (cy as f64 - by) / self.scale;
        let hit = self.layout.hit_test(lx, ly).cloned();
        let in_bar = lx >= 0.0 && ly >= 0.0 && lx <= self.layout.bar_w && ly <= self.layout.bar_h;
        match hit {
            Some(item) => match item.kind {
                LayoutKind::Button => {
                    let Some(slot) = item.slot else { return };
                    self.pressed = Some(slot);
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    if let Slot::Pinned(visual) = slot
                        && !self.snapshot.model.icons_locked
                        && self.pinned.get(visual).map(|p| !p.item.is_separator()).unwrap_or(false)
                    {
                        self.drag = DragState {
                            armed: true,
                            model_index: Some(self.pinned[visual].model_index),
                            original_visual: visual,
                            start: (lx, ly),
                            active: false,
                        };
                    }
                    self.update_item_targets();
                    self.render_now();
                }
                LayoutKind::Separator { .. } => {
                    // Pressing a separator does nothing (no drag, no click).
                }
            },
            None => {
                // Pressing the bar background in dynamic mode starts a window drag.
                if in_bar && self.snapshot.model.positioning_mode == PositioningMode::Dynamic {
                    if let Some((cx, cy)) = cursor_pos() {
                        self.window_drag = Some(WindowDrag {
                            start_cursor: (cx, cy),
                            start_win: (self.win_x, self.win_y),
                        });
                        unsafe {
                            SetCapture(self.hwnd);
                        }
                        self.hide_preview_now();
                        self.hide_tooltip();
                    }
                }
            }
        }
    }

    fn update_drag_window(&mut self) {
        let Some(drag) = self.window_drag else { return };
        let Some((cx, cy)) = cursor_pos() else { return };
        let nx = drag.start_win.0 + (cx - drag.start_cursor.0);
        let ny = drag.start_win.1 + (cy - drag.start_cursor.1);
        if nx != self.win_x || ny != self.win_y {
            self.win_x = nx;
            self.win_y = ny;
            set_window_screen_rect(self.hwnd, nx, ny, self.layout.win_w_px, self.layout.win_h_px, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn finish_window_drag(&mut self) {
        if self.window_drag.take().is_none() {
            return;
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        // The DPI may differ on the monitor the dock was dropped on.
        let new_scale = dpi_scale(self.hwnd);
        if (new_scale - self.scale).abs() > 0.001 {
            let bar_x = self.win_x as f64 + self.layout.headroom_px as f64;
            let bar_y = self.win_y as f64 + self.layout.headroom_px as f64;
            self.scale = new_scale;
            let pinned_items: Vec<DockItem> = self.pinned.iter().map(|p| p.item.clone()).collect();
            self.layout = compute_layout(&self.snapshot, &pinned_items, self.running.len(), self.scale);
            self.publish_headroom();
            self.resize_surfaces();
            self.win_x = bar_x.round() as i32 - self.layout.headroom_px;
            self.win_y = bar_y.round() as i32 - self.layout.headroom_px;
            set_window_screen_rect(self.hwnd, self.win_x, self.win_y, self.layout.win_w_px, self.layout.win_h_px, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if self.snapshot.model.positioning_mode == PositioningMode::Dynamic {
            let bar_x = (self.win_x + self.layout.headroom_px) as f64;
            let bar_y = (self.win_y + self.layout.headroom_px) as f64;
            let changed = (self.snapshot.model.dock_position_x - bar_x).abs() > 0.01 || (self.snapshot.model.dock_position_y - bar_y).abs() > 0.01;
            if changed {
                let dock_id = self.dock_id;
                let mut core = self.core.lock().unwrap();
                core.set_dock_position(dock_id, bar_x, bar_y);
                let model = core.dock(dock_id).cloned().unwrap_or_default();
                drop(core);
                self.snapshot.model = model;
            }
        }
        self.render_now();
    }

    fn publish_headroom(&self) {
        unsafe {
            let name = wide("CedroDockHeadroom");
            let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                self.hwnd,
                windows::core::PCWSTR(name.as_ptr()),
                Some(windows::Win32::Foundation::HANDLE(self.layout.headroom_px as isize as *mut core::ffi::c_void)),
            );
        }
    }

    fn on_lbutton_up(&mut self) {
        if self.window_drag.is_some() {
            self.finish_window_drag();
            return;
        }
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
        let was_dragging = self.drag.active;
        if was_dragging {
            // Commit the reordered pinned list to the model.
            let Some(model_index) = self.drag.model_index else {
                self.drag = DragState::default();
                return;
            };
            let final_visual = self.pinned.iter().position(|p| p.model_index == model_index).unwrap_or(self.drag.original_visual);
            let original = self.drag.original_visual;
            self.drag = DragState::default();
            self.pressed = None;
            if final_visual != original {
                // Translate the visual drop position into the model gap,
                // accounting for hidden items (e.g. the hidden Settings item).
                let from_model = model_index;
                let model_len = self.snapshot.model.items.len();
                let insert_after_removal = if let Some(next) = self.pinned.get(final_visual + 1) {
                    let next_model = next.model_index;
                    next_model - usize::from(next_model > from_model)
                } else {
                    model_len.saturating_sub(1)
                };
                let gap = if insert_after_removal >= from_model {
                    insert_after_removal + 1
                } else {
                    insert_after_removal
                };
                let dock_id = self.dock_id;
                self.mutate_core(|core| core.move_item_gap(dock_id, from_model, gap));
            } else {
                self.update_item_targets();
                self.render_now();
            }
            return;
        }
        self.drag = DragState::default();
        let pressed = self.pressed.take();
        if let Some(slot) = pressed {
            let hit = self.slot_at_cursor();
            if hit == Some(slot) {
                self.update_item_targets();
                self.execute_item_click(slot);
            }
        }
        self.update_item_targets();
        self.render_now();
        // Refresh hover state under the cursor (the click may have opened a dialog).
        let hit = self.slot_at_cursor();
        self.on_hover_changed(hit);
    }

    fn update_drag(&mut self) {
        let Some(model_index) = self.drag.model_index else { return };
        let Some(pos) = self.cursor_bar_local() else { return };
        let Some(current) = self.pinned.iter().position(|p| p.model_index == model_index) else {
            return;
        };
        let target = insertion_index(&self.layout, pos, Some(current));
        if target != current {
            let item = self.pinned.remove(current);
            let insert_at = target.min(self.pinned.len());
            self.pinned.insert(insert_at, item);
            // Keep the hovered/pressed identity on the dragged item.
            let new_slot = self.pinned.iter().position(|p| p.model_index == model_index).unwrap_or(insert_at);
            self.pressed = Some(Slot::Pinned(new_slot));
            self.hovered = Some(Slot::Pinned(new_slot));
            let old_bar_pos = self.bar_pos_px();
            let pinned_items: Vec<DockItem> = self.pinned.iter().map(|p| p.item.clone()).collect();
            self.layout = compute_layout(&self.snapshot, &pinned_items, self.running.len(), self.scale);
            let _ = old_bar_pos;
            self.render_now();
        }
    }

    fn on_exit_size_move(&mut self) {
        if self.snapshot.model.positioning_mode != PositioningMode::Dynamic {
            return;
        }
        let Some(r) = window_rect(self.hwnd) else { return };
        self.win_x = r.left;
        self.win_y = r.top;
        let bar_x = (r.left + self.layout.headroom_px) as f64;
        let bar_y = (r.top + self.layout.headroom_px) as f64;
        let changed = (self.snapshot.model.dock_position_x - bar_x).abs() > 0.01 || (self.snapshot.model.dock_position_y - bar_y).abs() > 0.01;
        if changed {
            let dock_id = self.dock_id;
            let mut core = self.core.lock().unwrap();
            core.set_dock_position(dock_id, bar_x, bar_y);
            let model = core.dock(dock_id).cloned().unwrap_or_default();
            drop(core);
            self.snapshot.model = model;
        }
    }

    fn on_dpi_changed(&mut self, wparam: WPARAM, lparam: LPARAM) {
        let new_dpi = hiword(wparam.0) as f64;
        if new_dpi > 0.0 {
            self.scale = new_dpi / 96.0;
        }
        let old_bar_pos = self.bar_pos_px();
        let suggested = lparam.0 as *const RECT;
        if !suggested.is_null() {
            let r = unsafe { *suggested };
            self.win_x = r.left;
            self.win_y = r.top;
        }
        let pinned_items: Vec<DockItem> = self.pinned.iter().map(|p| p.item.clone()).collect();
        self.layout = compute_layout(&self.snapshot, &pinned_items, self.running.len(), self.scale);
        self.resize_surfaces();
        if self.snapshot.model.positioning_mode == PositioningMode::Dynamic {
            // Keep the visible bar where it was (relative to the new headroom).
            let bar_w = self.layout.bar_w * self.scale;
            let bar_h = self.layout.bar_h * self.scale;
            let _ = (bar_w, bar_h);
            self.win_x = old_bar_pos.0.round() as i32 - self.layout.headroom_px;
            self.win_y = old_bar_pos.1.round() as i32 - self.layout.headroom_px;
            set_window_screen_rect(self.hwnd, self.win_x, self.win_y, self.layout.win_w_px, self.layout.win_h_px, SWP_NOZORDER | SWP_NOACTIVATE);
        } else {
            self.apply_position(false, old_bar_pos);
        }
        self.render_now();
    }
}

impl Drop for DockUi {
    fn drop(&mut self) {
        self.watcher_stop.store(true, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

/// Saves a layered canvas to `CEDRO_DUMP_DIR/<name>_<n>.png` when that
/// environment variable is set (debug aid for visual verification).
pub fn debug_dump_canvas(canvas: &LayeredCanvas, name: &str) {
    if let Ok(dir) = std::env::var("CEDRO_DUMP_DIR") {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        if n < 200 {
            let _ = canvas.save_png(&std::path::Path::new(&dir).join(format!("{name}_{n:03}.png")));
        }
    }
}

/// Debug logging helper, enabled by setting the `CEDRO_DEBUG` environment variable.
pub fn debug_log(msg: &str) {
    if std::env::var_os("CEDRO_DEBUG").is_none() {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("cedro_dock_debug.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

fn take_snapshot(core: &Arc<Mutex<AppCore>>, dock_id: u32) -> DockSnapshot {
    let core = core.lock().unwrap();
    let model = core.dock_or_first(Some(dock_id)).cloned().unwrap_or_default();
    let theme = core.active_theme();
    let surface = crate::theme_render::build_surface(&theme, &model);
    DockSnapshot {
        model,
        theme,
        surface,
        style: core.item_style(),
        popup: core.popup_theme(),
        loc: core.loc.clone(),
    }
}

fn exe_stem(exe_path: &str) -> String {
    let name = std::path::Path::new(exe_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| exe_path.to_string());
    match name.rfind('.') {
        Some(idx) if idx > 0 => name[..idx].to_string(),
        _ => name,
    }
}

fn folder_label(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    let label = std::path::Path::new(trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if label.trim().is_empty() {
        path.to_string()
    } else {
        label
    }
}

fn is_pinned_exe(exe_path: &str, pinned_paths: &[String]) -> bool {
    let file = std::path::Path::new(exe_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    for pinned in pinned_paths {
        if pinned.eq_ignore_ascii_case(exe_path) {
            return true;
        }
        let pinned_file = std::path::Path::new(pinned)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !pinned_file.is_empty() && pinned_file == file {
            return true;
        }
    }
    false
}

#[derive(Clone, Debug)]
enum ExtractJob {
    Program(String),
    Folder(String),
    Running { exe: String, window: isize },
}

/// Attaches the dock to the visible desktop surface: the `SHELLDLL_DefView`
/// window that hosts the desktop icons.
///
/// On Windows 10 and earlier, `SHELLDLL_DefView` lives inside a top-level
/// `WorkerW` created on demand by Progman; on Windows 11 24H2+ it is a direct
/// child of Progman and a window merely owned by Progman (or a child of
/// Progman/WorkerW) is not composited above the desktop wallpaper. The dock is
/// therefore a layered `WS_CHILD` of `SHELLDLL_DefView`: it stays part of the
/// desktop (Win+D keeps it visible, normal windows cover it) and remains
/// fully clickable and per-pixel transparent.
fn attach_to_desktop(hwnd: HWND) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND as H;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, SendMessageTimeoutW, SetParent, SetWindowLongPtrW, GWL_STYLE, SMTO_ABORTIFHUNG,
        WS_CHILD, WS_CLIPSIBLINGS, WS_POPUP,
    };

    struct Ctx {
        defview: isize,
        view_class: Vec<u16>,
    }
    unsafe extern "system" fn enum_proc(h: H, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        let mut buf = [0u16; 256];
        let len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(h, &mut buf) };
        let class = if len > 0 { from_wide(&buf[..len as usize]) } else { String::new() };
        if class == "WorkerW" {
            let view = unsafe { FindWindowExW(Some(h), None, PCWSTR(ctx.view_class.as_ptr()), PCWSTR::null()) };
            if let Ok(v) = view
                && !v.0.is_null()
            {
                ctx.defview = v.0 as isize;
                return windows::core::BOOL(0);
            }
        }
        windows::core::BOOL(1)
    }

    unsafe {
        let progman_name = wide("Progman");
        let progman = FindWindowW(PCWSTR(progman_name.as_ptr()), PCWSTR::null()).unwrap_or_default();
        if progman.0.is_null() {
            return;
        }
        // Ask Progman to create the icons WorkerW if it does not exist yet.
        let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        let view_class = wide("SHELLDLL_DefView");
        // 1. Classic layout: a top-level WorkerW hosting SHELLDLL_DefView.
        let mut ctx = Ctx {
            defview: 0,
            view_class: view_class.clone(),
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
        let mut defview = H(ctx.defview as *mut core::ffi::c_void);
        // 2. Windows 11 24H2+: SHELLDLL_DefView is a direct child of Progman.
        if defview.0.is_null() {
            defview = FindWindowExW(Some(progman), None, PCWSTR(view_class.as_ptr()), PCWSTR::null()).unwrap_or_default();
        }
        let target = if !defview.0.is_null() { defview } else { progman };
        let _ = SetParent(hwnd, Some(target));
        if !defview.0.is_null() {
            // Convert the popup into a child of the desktop icon host.
            let mut style = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            style = (style & !WS_POPUP.0) | WS_CHILD.0 | WS_CLIPSIBLINGS.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
        }
        // Top of the host's child z-order: above the desktop icons list.
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

#[allow(dead_code)]
fn _unused() {
    let _ = WM_APP;
    let _ = WM_NCCREATE;
    let _ = CREATESTRUCTW::default();
    let _ = WNDCLASSEXW::default();
    let _ = RectD::new(0.0, 0.0, 0.0, 0.0);
    let _ = window_query::WindowInfo { handle: 0, title: String::new() };
    let _ = FontWeight::Regular;
    let _ = PathBuf::new();
    let _ = Cell::new(0);
    let _ = create_popup_window;
    let _ = HWND_TOPMOST;
    let _ = SWP_NOMOVE;
    let _ = SWP_NOSIZE;
    let _ = TrackMouseEvent;
}
