# Cedro Modern Dock (Rust port) — Living Documentation

> **For agents:** this file is the primary orientation guide for AI coding agents
> working in this repository. Read it before changing code to learn how the
> project is organised, which business rules it enforces, and which pitfalls to
> avoid. It describes the current state of the project only.

## Maintenance Rules

1. **Update on every change.** Before committing a change that affects behavior,
   structure, architecture, data flow, integrations, or business rules, update the
   affected sections of this file.
2. **Current state only.** Describe the system as it exists today, in the present
   tense. No history, no changelog, no future plans.
3. **Verify every statement.** Each claim must be traceable to the code, tests, or
   configuration. If something cannot be verified, omit it.
4. **Keep the section order:** Overview, Business Rules, Architecture, Gotchas &
   Pitfalls. Write in English.
5. `README.md` presents the project (features, memory numbers, build steps); this
   file explains what the system does and why, its rules, architecture and pitfalls.

## Overview

Cedro Modern Dock is a Windows dock: one or more translucent, rounded launcher bars
that host pinned shortcuts (programs, folders, built-in Windows modules, separators
and a Settings item), show which pinned programs are running, mirror
running-but-unpinned apps taskbar-style, and offer live DWM window previews on hover.
It is a Rust rewrite of the .NET 9 / Avalonia 11.3 original, keeping its look,
features, 21-language UI, theme package format and `%APPDATA%\CedroModernDock` data
layout, while keeping the always-resident dock process free of any webview or GPU
device so idle memory stays around 25 MB working set.

The binary `CedroModernDock.exe` runs in two modes:

- **Dock process** (no arguments): one native Win32 layered window per configured
  dock, rendered with tiny-skia + DirectWrite and supervised by a hidden coordinator
  window; Tauri 2 runtime used only for the tray icon.
- **Settings process** (`--settings <page|-1> <dock_hwnd> <dock_id>`): a short-lived
  Tauri 2 + WebView2 window hosting the `ui/` frontend. Spawned by the dock on
  demand and exits when its window closes.

## Business Rules

1. **Configuration.** All settings and items persist to a root `AppModel` in
   `%APPDATA%\CedroModernDock\config.json` (camelCase keys, polymorphic `@type`
   item discriminators, enums as numbers with enum names accepted on read, UTF-8 BOM
   tolerated, unknown properties ignored, missing/corrupt file replaced by defaults).
   The root holds shared settings (`language`, `themeId`) and `docks`, a list of
   per-dock `DockModel`s each with its own stable numeric `id`, items, appearance,
   positioning and dock-level general behavior (show unpinned running apps, vertical
   dock, icon lock, hidden Settings item, discreet mode). A legacy flat single-dock
   config loads as one dock; saving mirrors the first dock's fields at the top level
   as well, so the original single-dock app can still read the file. A newly created
   config contains one dock with only the Settings item; first run also registers
   auto-start.
2. **Single instance.** A named mutex (`Global\CedroModernDock_SingleInstance`)
   guards the dock process; a second dock launch shows a localized warning
   (`dialog.singleInstance.message`) and exits. The `--settings` helper process does
   not take the mutex.
3. **Dock items.** Per dock. Five kinds: settings item (cannot be removed, but can be
   hidden from that dock via `hideSettingsItem` while remaining in config so it can
   be toggled back in place), Windows module
   (`start`, `mypc`, `trash`, `ctrlpnl`, `pconfig`), program (`.exe`), folder, and
   separator. The Recycle Bin module (`trash`) swaps its bundled icon between the
   full and empty shell icons (`trash.png` / `trash_empty.png`) based on the shell
   item count (`SHQueryRecycleBinW`), refreshed by the dock watcher only on docks
   that contain the module (polled every 5 s and forced immediately after the
   "Empty Recycle Bin" action); the Settings item list uses the same state-dependent
   icon with a 5 s cache. Items can be
   added (program/folder pickers, drag-and-drop, add-module
   modal, separator buttons, context menu), renamed, retargeted, reordered and
   removed from both the Settings list (buttons and pointer drag-reorder with a 2 px
   insertion indicator) and the dock (context menu when icons are unlocked,
   drag-reorder, drop insertion). Drop insertion places a file at the drop position.
   A hidden Settings item is left out of the dock's pinned slots/layout while keeping
   model indices intact; dock drop/separator insertion and drag-reorder map visual
   positions to model gaps. When no visible pinned items remain and no running apps
   are shown, that dock window is hidden while the process, other docks and tray stay
   active.
4. **Dock windows.** Each configured dock is its own layered `WS_CHILD` window of the
   desktop's `SHELLDLL_DefView` (fallbacks: the WorkerW hosting it, then Progman), so
   it stays above the wallpaper, below normal windows, survives Win+D, and never
   appears in the taskbar or Alt-Tab. Each uses
   `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED`, no `WS_EX_APPWINDOW`, no
   window region (per-pixel alpha only). A hidden coordinator window
   (`CedroDockHost`) owns the dock window lifecycle and handles cross-process
   refresh/wake messages. Each dock window exposes its id as the `CedroDockId`
   window property and its layout headroom as `CedroDockHeadroom`.
5. **Running apps.** Per dock: each dock has its own watcher thread and pinned-path
   set. Visible, non-tool, non-cloaked top-level windows are grouped by executable
   and enumerated by a 1.2 s watcher thread. Unpinned apps appear after an automatic
   separator, gated by that dock's `showUnpinnedRunningApps`; pinned programs get an
   indicator dot. Windows owned by the dock executable itself (Settings window, tray
   host, helper windows) are excluded. UWP/AppX frames owned by
   `ApplicationFrameHost.exe` are resolved to the real app via the child CoreWindow
   executable, cached per frame HWND; preview rows target the frame window. IME
   helper windows (`IME`, `MSCTFIME UI`) are excluded. `SystemSettings.exe` uses the
   bundled `windows_settings.png` icon. Clicking a single-window unpinned app activates
   it; with several windows the click does nothing (the preview popup picks windows).
6. **Previews.** Per dock: hovering a running program opens a popup 4 px outside that
   dock's bar (side depends on orientation and, for vertical docks, the horizontal
   anchor), with one live DWM thumbnail window per open window, a single-line
   ellipsized title, click-to-activate, and an overlay circular close button per row
   that appears while the pointer is over that row. Close posts `WM_CLOSE`, waits,
   re-queries the program's windows and rebuilds or hides the popup. The popup fades
   in/out.
7. **Context menus.** Per dock, custom-drawn layered windows themed by the shared
   active theme: header (item icon, label, running state/executable), actions (open
   location, new window, rename via native prompt, retarget, open file location, add
   separator after/here, close all windows, remove from dock, pin running app to dock,
   add program/folder, theme submenu with 11+ themes and a checkmark on the shared
   active one, lock/unlock icons, settings), danger styling for remove/close-all,
   separators, glyph icons and chevron. Every action targets only that dock's model
   (theme selection is shared). The Recycle Bin Windows module (`trash`) adds a
   danger "Empty Recycle Bin" action that calls `SHEmptyRecycleBinW` with the standard
   shell confirmation/progress UI on a background thread. Only one menu (plus
   submenu) is open at a time; clicks inside a submenu keep the parent open; outside
   clicks dismiss without being consumed. The dock background menu adds the quit
   action.
8. **Hover / press feedback.** Per dock: icon content scales while the hit area stays
   fixed: 300 ms local transition, CubicOut easing; leaving reverses without replay.
   Zoom is 1.3× by default (themes can override within 1.0–1.8×). The window reserves
   headroom so zoomed icons and theme shadows are never clipped; anchors, persisted
   positions and drag coordinates refer to the visible bar rectangle, not the larger
   window.
9. **Positioning.** Per dock: static (vertical/horizontal anchors + per-edge spacings
   0–100 px, plus a selected monitor persisted as that dock's `staticMonitor` device
   name with primary fallback) or dynamic (drag the bar background; position persisted
   in that dock's `dockPositionX/Y` on release, with DPI-change check). Switching
   static → dynamic seeds the dynamic position with that dock's current screen
   position (found via its `CedroDockId` window property). Static positioning resolves
   anchors against the selected monitor's work area (or the primary monitor when
   missing/unknown) and lays out with that monitor's effective DPI.
10. **Discreet mode.** Per dock, disabled by default. When enabled, a 50 ms timer
    checks the native cursor against that dock window rect with a 24 px approach
    margin; after that dock's `discreetModeDelay` (0–1000 ms, default 300) of idle
    time the whole bar fades to `discreetModeOpacity` (15–50 %, default 15) over
    300 ms and scales to 96 % over 350 ms. Approaching the dock, open Settings,
    context menus, previews, drag state and pressed buttons keep it awake. Geometry
    never changes.
11. **Appearance.** Per dock: dock color (12 presets + custom picker), transparency
    0–100 % (`dockTransparency` 0.0–1.0), corner rounding 0–30 px, padding 0–30 px
    (clamped on read and write), icon size 16–80 px, icon spacing 0–20 px,
    vertical/horizontal orientation, iOS-style duotone icon tinting
    (`tintColorRGB`, 12 presets, default 7th/blue): each pixel becomes
    `tint × luminance`, alpha preserved.
12. **Themes.** The active theme (`themeId`, default `cedro`) is shared by every dock
    for now. Cedro follows each dock's own appearance settings. Themes select dock
    surface (solid/gradient/opacity/radius/padding/border/highlight/shadow/skin
    9-slice image), hover zoom, indicators, separators, tooltips, menus and popups;
    omitted values fall back to the dock's user settings or Cedro defaults, and
    appearance controls owned by the theme are disabled in Settings. Built-ins are
    embedded JSON (`assets/themes/00-cedro … 10-aurore`); user themes live in
    `%APPDATA%\CedroModernDock\Themes\<id>` with folder name equal to manifest id
    (case-insensitive). Imports accept a folder, `.zip` or `.cedrotheme` package; the
    raw ZIP central directory is read directly (duplicate entry names are not
    merged), entries are validated (data-only, entry/byte limits, no traversal,
    reserved ids, schema/format version, size limits), staged, then swapped in.
    Create-from-current writes `theme.json` (snapshot of the selected dock's current
    look) and opens the folder in Explorer; export writes a `.cedrotheme` ZIP; delete
    asks for confirmation and revalidates identity; deleting the active theme falls
    back to `cedro`. Import, create and delete make the affected theme active for all
    docks.
13. **Launching.** Per dock items: clicking a pinned program launches its exe; `.lnk`
    shortcuts keep launch target, raw argument string and working directory, with
    Windows Installer resolution for advertised shortcuts and Squirrel `Update.exe`
    handling. Resolved target and working directory expand environment variables and
    normalize 8.3 short paths to long paths (`GetLongPathNameW`). Failures show a
    localized warning (`dialog.programNotFound.*`) and never crash the dock.
    UAC-required programs are retried via the `runas` verb. Folders open in Explorer,
    "open location" reveals the item in Explorer, Windows modules launch via
    `explorer.exe` shell targets (`shell:StartMenu`-style) with SendInput Windows-key
    fallback for the Start Menu.
14. **Icons.** Shared cache extraction order: cached PNG → `PrivateExtractIcons`
    256 px exe resource → running window icon (`WM_GETICON`/class) → folder shell
    image list (jumbo) → AppX manifest logo. Results are PNG files in
    `%APPDATA%\CedroModernDock\iconsCache` named `program_<sha256>.png` (exe) or
    `folder_v3_<sha256>.png` (folder), identical to the original app's cache naming.
15. **Settings window.** Single window; a sidebar dock picker lists the configured
    docks with add and remove buttons (the last dock cannot be removed; new docks
    start with only the Settings item and cycle default anchors so they do not stack
    on the previous dock). All settings pages target the selected dock; dock items,
    icons customization, dock customization and positioning are per dock, while the
    General page separates shared Language and Start with Windows from the selected
    dock's behavior toggles. Six pages (Dock items, Icons Customization, Dock
    Customization, Themes, Dock Positioning, General). Dock Positioning offers a
    monitor selector in static mode (enumerated displays with number, primary flag and
    resolution), and General has a toggle to hide the Cedro Settings dock item (Dock
    items still lists it with a "Hidden on dock" detail). Every change persists
    immediately, posts `WM_APP_REFRESH` to the coordinator and refreshes the UI from
    the returned snapshot for the selected dock. The sidebar language selector and
    the General-language selector stay in sync; changing language updates the
    settings window title, all dock menus, tooltips, and the tray menu. Opening
    Settings from a dock's context menu or Settings item selects that dock. The
    window uses a dark DWM title bar and exits its process when closed. A "state
    changed" notification from the dock (e.g. items edited from a dock context menu)
    makes the settings process reload config.json and re-render while keeping the
    selected dock when it still exists.
16. **Tray.** Tray icon with tooltip "Cedro Modern Dock", menu `Open Settings…` /
    `Exit` (localized), left click opens Settings. Closing the settings window or all
    Tauri windows never exits the dock process; Exit shuts every dock window down,
    kills the settings process if any, and exits.
17. **Localization.** 21 language bundles (English first, selected language overlays,
    missing keys fall back to English). The selected language persists as the shared
    `language` enum index (0 = English).
18. **Startup.** Panic hook appends to `crash-log.txt`; PerMonitorV2 DPI awareness;
    single-instance guard; Tauri setup loads `AppCore` (creating default config and
    enabling auto-start on first run), creates the dock coordinator host (which
    creates one dock window per configured dock), starts each dock's watcher, builds
    the tray. `RunEvent::ExitRequested` without exit code is prevented to keep the
    process alive with no Tauri windows.
19. **Diagnostics.** `CEDRO_DEBUG=1` logs to `%TEMP%\cedro_dock_debug.log`;
    `CEDRO_DUMP_DIR` writes the rendered canvases to PNG files. Both are opt-in and
    have no effect when unset.

## Architecture

### Components (this repository)

- `main.rs` — routes between `run()` (dock) and `run_settings(page, dock_hwnd, dock_id)`
  (settings helper).
- `lib.rs` — crash logger, `request_app_exit`, tray construction/localization
  (`build_tray_menu`, `refresh_tray_menu`), dock-mode Tauri setup (`AppState`,
  `dock::create_dock_host`, tray) and invoke handler, `run_settings` with the same
  invoke handler and a `settings` window created in `setup`.
- `core.rs` — `AppCore` { config: `AppModel`, repository, localizer, theme service }:
  load/save, `reload_from_disk` (used by both processes), dock lookup
  (`dock`, `dock_or_first`, `dock_mut`), dock management (`add_dock`,
  `remove_dock`), shared language/theme mutations, per-dock mutation helpers taking
  `dock_id` that clamp and persist (items, appearance, positioning, discreet mode),
  `ThemeDeleteOutcome`.
- `model.rs` / `config.rs` — `AppModel` root (shared `language`, `themeId`, `docks`)
  and per-dock `DockModel`, JSON compatibility/clamping, legacy flat config
  migration and dual-write mirror, repository reads/writes UTF-8 (strips BOM) and
  tracks `was_default_created`.
- `positioning.rs`, `discreet.rs`, `localization.rs`, `program_resolver.rs`,
  `window_title.rs`, `paths.rs` — pure logic + unit tests.
- `theme/` — `color.rs`, `json.rs`, `manifest.rs`, `parser.rs` (validated
  `LoadedTheme`), `repo.rs` (folder/zip install, export, delete, author guide),
  `rawzip.rs` (central-directory ZIP reader over flate2), `service.rs` (embedded +
  user themes, gallery data, mini-preview descriptors, create-from-current taking a
  dock model and shared theme id).
- `theme_render.rs` — `DockSurface`, `ItemVisualStyle` (indicator/separator),
  `PopupTheme` (menu/tooltip colors), `zoom_headroom`, `build_surface`,
  `build_item_style`, `build_popup_theme`.
- `render/` — `pixmap.rs` (tiny-skia helpers: fill/stroke round rects, shadows,
  bitmaps, tint, nine-slice), `assets.rs` (embedded icon/png lookup + data URLs),
  `text.rs` (`TextEngine`: DirectWrite layout, custom `IDWriteTextRenderer` that
  rasterises each glyph run with `IDWriteGlyphRunAnalysis` ClearType 3×1 alpha
  textures and alpha-blends it into the pixmap).
- `dock/` — native UI:
  - `mod.rs`: `DockHost` (hidden coordinator window `CedroDockHost` owning the dock
    windows, handling `WM_APP_REFRESH` disk reload + dock-window sync,
    `WM_APP_WAKE`/`WM_APP_SETTINGS_CLOSED` broadcast and exit requests), `DockUi`
    (one per dock: window creation, anchor parent resolution, message loop, timers,
    hover/press/drag state, watcher, dynamic window drag, file drop, context menu
    orchestration, discreet mode, settings-process communication), global dock-hwnd
    registry and `post_local_refresh_except`.
  - `layout.rs`: `compute_layout` (bar, items, separator, headroom, per-DPI window
    size), `insertion_index`.
  - `render.rs`: scene composition (`compose_frame`, icons, indicators, zoom
    transforms, bar opacity/scale, tinting).
  - `preview.rs`: preview popup layered window, DWM thumbnail child windows
    (`DwmRegisterThumbnail`), close-button windows, fade timers, hit tests (destroys
    its native windows on drop).
  - `menu.rs`: menu model → layout → layered window rendering, hover/click mapping
    (destroys its native window on drop).
  - `tooltip.rs`: tooltip layered window (destroys its native window on drop).
    `dialogs.rs`: GDI-drawn modal prompt window + `MessageBoxW` warnings.
    `glyphs.rs`: SVG path subset parser (M/L/H/V/A/C/Z) stroking 16×16 line icons.
    `icon_cache.rs`: runtime icon bitmaps. `messages.rs`: window message, timer and
    timing constants.
- `settings.rs` — settings-process backend: `AppState` { core, dock_hwnd (coordinator
  in dock mode), selected_dock_id }, `current_dock_id`, `snapshot`, child-process
  management (`open_settings(app, page, dock_id)`, `is_open`,
  `close_settings_process`, `find_settings_window`), `WM_SETTINGS_NAVIGATE` (page +
  dock id) / `WM_SETTINGS_RELOAD` subclass, dark title bar helper,
  `create_settings_window`, snapshot builder (`build_state(core, selected_dock_id)`:
  strings, dock list, selected dock id, theme cards, item icon data URLs, color CSS,
  spacing presets, monitor list and selected static monitor, `hideSettingsItem`, …),
  dock-window lookup by `CedroDockId`, and 22 Tauri commands (`settings_get_state`,
  `settings_wake`, `settings_select_dock`, `settings_add_dock`,
  `settings_remove_dock`, `settings_update`, `settings_add_program`,
  `settings_add_folder`, `settings_add_module`, `settings_add_separator`,
  `settings_remove_item`, `settings_move_item_up/down`, `settings_move_item`,
  `settings_set_language`, `settings_apply_theme`, `settings_import_theme`,
  `settings_create_theme`, `settings_reload_themes`, `settings_open_themes_folder`,
  `settings_export_theme`, `settings_delete_theme`).
- `win32/` — `layered.rs` (window class registration, popup/child window creation,
  `LayeredCanvas` with DIB section + `UpdateLayeredWindow`), `util.rs` (`wide`,
  parent-client-origin compensation, monitor enumeration `list_monitors` /
  `monitor_work_area_for_device` / `monitor_dpi_for_device` with effective DPI),
  `window_query.rs` (taskbar/open window enumeration, UWP frame resolution, activate,
  close), `icons.rs` (extraction/cache), `launcher.rs` (including `empty_recycle_bin`
  via `SHEmptyRecycleBinW` and `recycle_bin_is_empty` via `SHQueryRecycleBinW`),
  `shortcut.rs` (`.lnk` via `IShellLinkW`/`IPersistFile` +
  Windows Installer), `system.rs` (auto-start registry, single-instance mutex),
  `mouse_hook.rs` (menu-scoped low-level mouse hook).
- `ui/` — Settings frontend: `index.html`, `styles.css`, `app.js` (state `S`,
  `render()` builds the whole page from the snapshot; sidebar dock picker with
  add/remove; `invoke` wrapper over `window.__TAURI__.core`; listens to
  `state-changed` and `navigate`; modals; slider / toggle / radio / swatch binding;
  pointer drag-reorder with gap resolution).
- `assets/` — `i18n/*.properties` (21 Java-format bundles), `themes/*.json` (11
  built-ins), `icons/` (bundled PNGs), `THEMES.md` (theme guide, mirrored in
  `docs/THEMES.md`).

### Data Flow

- **Dock startup**: `main` → `run()` → crash logger → DPI awareness → single-instance
  guard → `tauri::Builder` setup: `AppCore::load_default()` (default config creation
  enables auto-start) → `dock::create_dock_host` (hidden coordinator window; loads
  configured dock ids; creates one `DockUi` window per dock, each taking its own
  layout/snapshot and painting its first frame) → tray → `app.run` event loop
  (prevents exit when no Tauri windows remain).
- **Dock UI loop**: each dock window has its own message loop routing via
  `GWLP_USERDATA` to its `DockUi`; window messages (`WM_MOUSEMOVE`, `WM_LBUTTON*`,
  `WM_RBUTTONUP`, `WM_MOUSELEAVE`, `WM_MOUSEWHEEL` via hook/menu messages,
  `WM_DROPFILES`, `WM_TIMER`, `WM_DPICHANGED`, `WM_APP_*`) drive that dock's state
  changes; hover/press scale animations run on a 16 ms timer; rendering composes the
  scene into a pixmap, applies discreet-mode opacity/scale, alpha-blends into the
  layered canvas and calls `UpdateLayeredWindow`. Timers are created on demand and
  stopped when idle.
- **Settings changes**: `ui/app.js` invokes a command targeting the settings process's
  selected dock → mutates `AppCore` (which saves `config.json`) (dock management
  commands add/remove/select docks) → `apply_and_return` posts `WM_APP_REFRESH`
  (+ `WM_APP_WAKE`) to the coordinator hwnd and returns `build_state` for the
  selected dock. The coordinator's `WM_APP_REFRESH` handler locks the shared core,
  reloads config, localization and themes from disk, refreshes the tray menu if the
  language changed, then `sync_docks` destroys windows of removed docks, creates
  windows for new docks, refreshes existing docks (rebuilding snapshot,
  pinned/running slots, layout, window size/position, icons async and rendering).
  Dynamic-mode refreshes of an existing dock keep the in-memory bar position
  (`old_bar_pos`).
- **Dock → Settings**: context-menu edits in a dock update that dock's config (or the
  shared theme) and post `WM_SETTINGS_RELOAD` to the settings window; shared-theme
  edits also post `WM_APP_REFRESH_LOCAL` to the other dock windows so they rebuild
  from the shared in-memory core without disk I/O. The settings subclass handler
  reloads core and emits `state-changed` with a fresh snapshot for the selected dock.
- **Settings lifecycle**: `open_settings(app, page, dock_id)` focuses/navigates an
  existing child process (posting `WM_SETTINGS_NAVIGATE` with page and dock id) or
  spawns `current_exe --settings <page> <coordinator_hwnd> <dock_id>`. The settings
  window's `Destroyed` event posts `WM_APP_SETTINGS_CLOSED` to the coordinator (which
  wakes all docks) and the Tauri event loop of the helper process ends, terminating
  it (WebView2 helpers exit too). `request_app_exit` kills the child if still
  running.
- **Watcher**: each dock has a background thread (COM STA initialized for the
  thread) looping every 1.2 s (in 50 ms slices), computing `WatcherResult` { taskbar
  windows, pinned exes with open windows, Recycle Bin emptiness } for that dock's
  pinned paths and posting a boxed pointer via `WM_APP_WATCHER` to its own window;
  the Recycle Bin query (`SHQueryRecycleBinW`) runs only on docks containing the
  module, is cached in the watcher loop for 5 s between polls, and can be forced
  early (the Empty Recycle Bin action sets a flag checked during the sleep slices).
  The UI thread reconciles running slots by exe path, swaps the Recycle Bin module
  icon when its empty state changes, starts preview/icon work, diffs and re-renders.
  Icon extraction for new items runs on background threads and posts
  `WM_APP_ICON_READY`; failed extractions are not re-queued immediately (they
  retry on the next dock refresh/relayout) to avoid spinning worker threads.
- **Preview**: hover timer (420 ms) fires → background query of the app's windows →
  `WM_APP_PREVIEW_RESULT` → popup window positioned, thumbnails registered, fade timer
  drives alpha; row hover shows the close button (native window tracked by a check
  timer); leave starts a debounce (80 ms) then fade-out and teardown.
- **Drag/drop**: `DragAcceptFiles` on each dock window; `WM_DROPFILES` resolves each
  path (`.lnk` via shortcut resolver, exe, folder) and inserts a new item at the drop
  index in that dock, saves, refreshes and notifies Settings. Pinned icons can be
  dragged to reorder them when `iconsLocked` is false (4 px threshold, live gap
  index, dashed insertion outline, committed with `core.move_item_gap(dock_id, …)`).

### Integrations

- Win32: window creation/subclassing, `SetParent` under `SHELLDLL_DefView`, layered
  windows + `UpdateLayeredWindow`, window properties (`SetPropW`/`GetPropW`),
  `DwmRegisterThumbnail` / `DwmSetWindowAttribute`
  (cloaking/attributes), `PrivateExtractIcons`, shell image lists, `IShellLinkW` /
  `IPersistFile`, `ShellExecuteExW`/`CreateProcessW`, `SHQueryRecycleBinW`,
  `SHEmptyRecycleBinW`, `SendInput`, registry Run key,
  `CreateMutexW`, `MessageBoxW`, low-level mouse hook, `DragAcceptFiles`.
- DirectWrite (layout, font fallback, glyph run analysis), tiny-skia, image crate.
- Tauri 2 (`tauri` 2.x, `tray-icon`, `image-png`), WebView2 via Tauri for the settings
  window, `rfd` native file dialogs, `zip` (export only) and `flate2` (raw zip reader
  and export), `winreg`, `roxmltree` (AppX manifests), `sha2`, `base64`.

## Gotchas & Pitfalls

- **Multi-dock coordinator.** All dock windows are owned by the hidden `CedroDockHost`
  window; cross-process refreshes/wakes from Settings go to the coordinator hwnd
  stored in `AppState.dock_hwnd`, never directly to an individual dock. The
  coordinator reloads disk config once, then creates/destroys/refreshes dock windows
  so adding or removing docks from Settings is just a config change plus refresh.
  In-process shared-state changes (e.g. theme picked from a context menu) use
  `WM_APP_REFRESH_LOCAL` posted to the other dock windows rather than reloading disk.
  Each dock's WndProc resolves its `DockUi` from `GWLP_USERDATA`; the `CedroDockId`
  and `CedroDockHeadroom` window properties are read cross-process by Settings (e.g.
  to find the dock window whose static→dynamic switch should seed its position).
- **Selected dock fallback.** The settings process stores the selected dock id
  (`AppState.selected_dock_id`) and falls back to the first configured dock whenever
  that id no longer exists; removing the selected dock reselects the first remaining
  one. The last dock cannot be removed. Adding/removing docks and selecting a dock
  are Tauri commands; opening Settings from a dock passes that dock's id.
- **First dock dual-write.** `AppModel` serializes `docks` plus the first dock's
  fields at the top level and shared `language`/`themeId`. Config loading treats a
  file with `docks` as the new format and a flat file without it as a legacy
  single-dock config. Keep both paths working when adding fields: per-dock fields
  belong on `DockModel`, shared fields on `AppModel`, and both need serde defaults.
- **Desktop attachment.** On Windows 11 (build 26300 at least) a window merely
  *owned* by Progman/WorkerW is not composited above the desktop. Each dock must be a
  `WS_CHILD` of `SHELLDLL_DefView` (find it as a child of Progman; else find the
  WorkerW that hosts `SHELLDLL_DefView`; else Progman). Its coordinates are relative
  to the parent's client origin, which is not (0,0) when the desktop spans monitors
  with negative coordinates (here `(-2560, 0)`). Always use
  `win32::util::parent_client_origin` / `set_window_screen_rect`; `LayeredCanvas`
  compensates inside `present_alpha`. Never mix raw screen coordinates into
  `SetWindowPos`/`UpdateLayeredWindow` for a dock.
- **No window region.** `UpdateLayeredWindow` fails with `E_INVALIDARG` on a window
  that has a region set (`SetWindowRgn`). Per-pixel alpha already provides rounded
  corners; do not add regions (an earlier close-button region attempt broke
  presentation).
- **Child windows and DWM thumbnails.** Thumbnail hosts and close buttons are
  top-level layered popups owned/positioned in screen coordinates, not children of
  the dock, because the dock is a child of the desktop view. Their positions must be
  recomputed when the dock moves. Per-dock popups/menus/tooltips destroy their native
  windows on drop so removing a dock does not leak them.
- **Coordinates are physical pixels.** Everything in the renderer, layout and canvas
  is in physical pixels at the monitor DPI (`dpi_scale(hwnd)`); only theme values are
  DIPs scaled at layout time. The window is re-laid out on `WM_DPICHANGED`. For
  static positioning on a selected monitor, the refresh path derives the scale with
  `GetDpiForMonitor` for that monitor instead of relying on `WM_DPICHANGED`, because
  the dock is a child desktop window. The settings process also opts into
  PerMonitorV2 so monitor enumeration is in physical pixels.
- **`UpdateLayeredWindow` on the dock's UI thread only**, with a `BLENDFUNCTION`
  (source-over) and the DIB kept in the `LayeredCanvas`. When the window is hidden or
  its size changes, re-ensure the DIB size; always pass the parent-relative position.
- **Settings process env inheritance.** The settings process is spawned with
  `Command::new(current_exe)`, so it inherits environment variables of the dock (used
  for `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` debugging). The child is not sandboxed;
  killing it is the dock's responsibility on exit.
- **WebView2 lifetime.** Tauri keeps the WebView2 environment alive for the process
  lifetime, which is why Settings lives in its own process. Do not create a webview in
  the dock process (it would add ~100 MB of committed memory permanently).
- **Core reloads.** The dock process and the settings process each own an `AppCore`.
  After the settings process writes `config.json`, the dock coordinator reloads from
  disk on `WM_APP_REFRESH` and refreshes every dock; after a dock edits config from
  its menus, it posts `WM_SETTINGS_RELOAD` so the settings frontend reloads. Each
  `DockUi` refreshes only its own dock slice from the shared core.
- **Theme ZIPs.** The `zip` crate merges duplicate entry names, which breaks
  theme-package validation rules; `theme/rawzip.rs` reads the central directory
  directly and reports duplicates. `zip` is used only when writing exports.
- **Text rendering.** `render/text.rs` uses `DWriteCreateFactory(SHARED)` and a
  custom `IDWriteTextRenderer` implemented with `#[implement]` (needs the
  `windows-core` crate directly, separate from `windows`). `CreateGlyphRunAnalysis`
  only supports GDI-compatible rendering modes (`DWRITE_RENDERING_MODE_NATURAL`), and
  `DWRITE_TEXTURE_CLEARTYPE_3x1` needs 3 bytes per pixel (averaged to grayscale
  coverage); `DWRITE_TEXTURE_ALIASED_1x1` returns an empty rect with NATURAL.
- **Direct2D is not used.** Text was originally rendered through a Direct2D bitmap
  render target; creating it lazily pulled in a D3D/DXGI device and grew the dock
  process by ~30 MB after the first text draw. Do not reintroduce D2D/D3D in the dock
  process.
- **Menus and the real cursor.** The context menu is a layered `WS_POPUP` with a
  low-level mouse hook for outside clicks. Synthetic `WM_MOUSEMOVE` tests conflict
  with the real cursor position (queued moves over the menu reset hover/closing
  submenus); move the real cursor over the target item when testing menus.
- **Window drag.** Dynamic drag is a manual loop (mouse capture, `set_window_screen_rect`,
  DPI re-check on release, persist that dock's `dockPositionX/Y` with
  `positioningMode` dynamic), not `WM_NCLBUTTONDOWN`, because the dock is a child
  layered window.
- **Native prompt dialog.** Rename uses a GDI-drawn modal window (`dock/dialogs.rs`)
  because the dock process has no webview; warning boxes use `MessageBoxW`. The modal
  loop pumps messages for the dialog only; do not create it during ongoing animations
  that assume the dock message loop is running.
- **Tray labels** are built from the dock process's core at startup and rebuilt by
  `refresh_tray_menu` when the coordinator sees a language change on reload.
- **Testing with real input.** `CopyFromScreen` screenshots include the window frame;
  the settings webview client origin is inside the window frame (offset equals the
  non-client area). Prefer DOM-derived coordinates or image analysis over eyeballing
  scaled screenshots when synthesizing clicks.
- **Test config.** The port shares `%APPDATA%\CedroModernDock\config.json` with the
  original app; tests that edit settings modify the live user config. Keep a backup
  before testing and restore it afterwards.
