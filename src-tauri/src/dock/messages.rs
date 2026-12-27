//! Custom window messages and timer ids posted to the dock window.

/// Base for private messages (WM_APP).
pub const WM_APP_BASE: u32 = 0x8000;

/// Settings/model/theme/language changed: rebuild snapshot, layout, repaint.
pub const WM_APP_REFRESH: u32 = WM_APP_BASE + 1;
/// Watcher thread result (`lparam` = `*mut WatcherResult`).
pub const WM_APP_WATCHER: u32 = WM_APP_BASE + 2;
/// A background icon extraction finished (`lparam` = `*mut IconReadyMsg`).
pub const WM_APP_ICON_READY: u32 = WM_APP_BASE + 3;
/// Preview window query finished (`lparam` = `*mut PreviewResultMsg`).
pub const WM_APP_PREVIEW_RESULT: u32 = WM_APP_BASE + 4;
/// Low-level mouse hook reported a button-down anywhere (outside-click check).
pub const WM_APP_MENU_OUTSIDE_CLICK: u32 = WM_APP_BASE + 5;
/// Pointer moved over a menu window (`lparam` = screen x,y).
pub const WM_APP_MENU_POINTER: u32 = WM_APP_BASE + 6;
/// Click on a menu window (`lparam` = screen x,y).
pub const WM_APP_MENU_CLICK: u32 = WM_APP_BASE + 7;
/// Pointer entered/left the preview popup (`wparam`: 1 = over/enter, 0 = leave).
pub const WM_APP_PREVIEW_MOUSE: u32 = WM_APP_BASE + 8;
/// Mouse press on the preview popup (`lparam` = screen x,y).
pub const WM_APP_PREVIEW_CLICK: u32 = WM_APP_BASE + 9;
/// Native close button event (`wparam` = button id, `lparam`: 1 = leave, 2 = click).
pub const WM_APP_CLOSE_BTN: u32 = WM_APP_BASE + 10;
/// Settings webview window was destroyed.
pub const WM_APP_SETTINGS_CLOSED: u32 = WM_APP_BASE + 11;
/// Wake discreet mode (e.g. settings interaction).
pub const WM_APP_WAKE: u32 = WM_APP_BASE + 12;
/// Quit the application.
pub const WM_APP_EXIT: u32 = WM_APP_BASE + 13;
/// Refresh a dock window from the shared in-memory core without reloading disk.
pub const WM_APP_REFRESH_LOCAL: u32 = WM_APP_BASE + 14;

pub const TIMER_ANIMATION: usize = 1;
pub const TIMER_TOOLTIP: usize = 2;
pub const TIMER_PREVIEW_HIDE: usize = 3;
pub const TIMER_PREVIEW_CLOSE_REFRESH: usize = 4;
pub const TIMER_PREVIEW_FADE: usize = 5;
pub const TIMER_DISCREET: usize = 6;
pub const TIMER_CLOSE_BTN_CHECK: usize = 7;

pub const ANIMATION_INTERVAL_MS: u32 = 16;
pub const TOOLTIP_DELAY_MS: u32 = 420;
pub const PREVIEW_HIDE_DEBOUNCE_MS: u32 = 80;
pub const PREVIEW_CLOSE_REFRESH_MS: u32 = 500;
pub const PREVIEW_FADE_TICK_MS: u32 = 12;
pub const PREVIEW_FADE_MS: f64 = 120.0;
pub const DISCREET_POLL_MS: u32 = 50;
/// Recycle Bin shell-state poll cadence (the running-window watcher itself
/// still ticks every ~1.2 s).
pub const RECYCLE_BIN_POLL_INTERVAL_MS: u64 = 5000;
