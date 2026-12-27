# Cedro Modern Dock — Rust + Tauri port

A native-Windows rewrite of **Cedro Modern Dock** (originally .NET 9 / Avalonia 11.3).
It keeps the look, feature set, 21 UI languages, theme package format and
`%APPDATA%\CedroModernDock` data layout of the original app, while cutting idle
memory by roughly an order of magnitude.

| | Original (.NET 9 / Avalonia) | This port (Rust, release build) |
|---|---|---|
| Dock process, idle | ~275–288 MB working set | **~25 MB** working set · ~4.7 MB private WS · ~6.4 MB commit |
| Hovering (tooltip + live preview) | — | ~25 MB (no growth) |
| Context menu open | — | ~26 MB |
| Settings window open | same process | dock unchanged (~26 MB) + a separate settings process (~32 MB) + WebView2 helpers — all of it exits when Settings closes |

Numbers were measured on Windows 11 Pro (build 26300) with
`Win32_PerfFormattedData_PerfProc_Process` (`WorkingSet`, `WorkingSetPrivate`,
`PrivateBytes`). The debug build idles around 29–31 MB working set. The dock
process never initialises WebView2; WebView2 only exists inside the short-lived
Settings process.

## Features

- **Multiple docks**: each dock has its own items, appearance, positioning and
  behavior settings (show unpinned apps, vertical layout, icon lock, hidden Settings
  item, discreet mode); the active theme, language and "Start with Windows" are
  shared. Add, remove and switch docks from the Settings sidebar; the last dock cannot
  be removed.
- **Dock bar**: horizontal or vertical, translucent rounded panel with configurable
  color, transparency, rounding and padding; hover zoom (1.3× default, theme
  overridable), running indicators, separators, drag-reorder (icons unlocked) and
  free dragging in dynamic positioning mode; static mode can target any selected
  monitor.
- **Items**: programs, folders, `.lnk` shortcuts (launch target, arguments and
  working directory preserved, including Squirrel/Windows Installer shortcuts),
  built-in Windows modules (Start Menu, My Computer, Recycle Bin with an "Empty
  Recycle Bin" context-menu action and an empty/full state icon, Control Panel,
  Windows Settings), separators,
  and the Settings item (which can be hidden in favor of the tray icon). Missing
  executables show a localized warning; UAC elevation is handled with the `runas`
  verb.
- **Running apps**: running-but-unpinned apps appear after an automatic separator,
  grouped by executable, with UWP/AppX frame resolution, icon extraction and
  caching, and filtering of the dock's own windows.
- **Live previews**: hover a running app for a popup with one live DWM thumbnail
  per window, window titles, click-to-activate and a taskbar-style close button
  per thumbnail (posts `WM_CLOSE`, then re-queries the program's windows).
- **Menus & tooltips**: themed context menus with glyph icons, submenus (themes),
  checkmarks, localized labels, outside-click dismissal, and a themed tooltip.
- **File drop**: drop programs, shortcuts or folders from Explorer/desktop onto the
  dock to add them where you dropped them.
- **Discreet mode**: dims to 15–50 % opacity and shrinks to 96 % after a
  configurable idle delay (0–1000 ms), waking when the pointer approaches or while
  Settings/menus/previews/dialogs are active.
- **Themes**: 11 built-in themes plus third-party themes (`Themes\<id>\theme.json`
  folders, `.cedrotheme`/`.zip` packages): import, create from current settings,
  export, delete, reload; theme gallery with live mini previews; theme data covers
  dock surface (solid/gradient/shadow/highlight/border/skin images), hover zoom,
  indicators, separators, tooltips, menus and popups.
- **Settings window**: six pages (Dock items, Icons Customization, Dock
  Customization, Themes, Dock Positioning, General) with a sidebar dock picker
  (switch/add/remove docks), drag-reorder item list, sliders with live dock updates,
  toggles, color presets + custom color picker, language selector (sidebar +
  General), modals for add-module / create / delete / messages / acknowledgements.
- **Localization**: 21 languages, English fallback for missing keys; dock tooltip,
  context menus, Settings window and tray menu follow the selected language.
- **System integration**: tray icon (Open Settings / Exit, left click opens
  Settings), start with Windows (registry, enabled by default on first run),
  single-instance guard with localized warning, per-monitor DPI awareness v2,
  crash logger (`crash-log.txt`).
- **Data compatibility**: `%APPDATA%\CedroModernDock\config.json` (same keys plus a
  `docks` list; legacy single-dock configs load as one dock and the first dock is
  still mirrored at the top level; polymorphic `@type` items, numeric enums, UTF-8
  BOM tolerated), `Themes\`, `iconsCache\` (`program_<sha256>.png`,
  `folder_v3_<sha256>.png`).

## How it works

```
CedroModernDock.exe                      (dock process — always resident)
 ├─ hidden coordinator window (CedroDockHost) owning dock lifecycle/refresh
 ├─ one native Win32 layered window per configured dock (WS_CHILD of
 │   SHELLDLL_DefView / WorkerW / Progman), rendered with tiny-skia + DirectWrite
 │   glyph-run alpha textures and presented with UpdateLayeredWindow
 ├─ Tauri 2 runtime: tray icon only (no webview is ever created here)
 ├─ per-dock watcher thread (running windows, 1.2 s) + icon-extraction threads
 └─ spawns on demand:
      CedroModernDock.exe --settings <page> <coordinator_hwnd> <dock_id>
        └─ Tauri 2 + WebView2 window hosting ui/ (vanilla HTML/CSS/JS)
           writes config.json, posts WM_APP_REFRESH to the coordinator, exits on close
```

- **Why native Win32 for the dock?** On current Windows 11 builds a window that is
  merely *owned* by the desktop is not composited above it. The dock must be a
  `WS_CHILD` layered window of `SHELLDLL_DefView` (the desktop icon view), which
  makes it stay above the wallpaper and below normal windows, survive Win+D and
  stay out of the taskbar/Alt-Tab.
- **Why a separate settings process?** Tauri keeps the WebView2 environment alive
  for the lifetime of the process; isolating Settings in a child process lets the
  dock process stay at ~25 MB and lets every byte of WebView2 memory be reclaimed
  the moment the window closes.
- **Text rendering** uses DirectWrite layout + `IDWriteGlyphRunAnalysis` ClearType
  alpha textures blended straight into the tiny-skia pixmaps — no Direct2D, no D3D
  device, no GDI text surface.

## Repository layout

```
src-tauri/            Rust crate (cedro-modern-dock, bin CedroModernDock)
  src/
    main.rs           entry point: dock process vs `--settings` helper process
    lib.rs            Tauri setup, tray, invoke handlers, exit handling
    settings.rs       settings window backend + Tauri commands (runs in the settings process)
    core.rs           AppCore: AppModel + repository + localizer + themes, mutation helpers
    model.rs          AppModel (shared settings + docks), DockModel, items, enums, defaults, JSON shape
    config.rs         config.json repository (BOM tolerant, unknown keys ignored, legacy migration)
    positioning.rs    static anchors / dynamic position resolution
    discreet.rs       monotonic idle state for discreet mode
    localization.rs   21 language bundles
    program_resolver.rs, window_title.rs, paths.rs
    theme/            color, JSON helpers, manifest, parser/validator, repository
                      (raw ZIP central-directory reader), service
    theme_render.rs   theme + settings -> dock surface / item style / popup colors
    render/           pixmap helpers, assets, DirectWrite text engine
    dock/             dock UI: mod.rs (message loop/state), layout, render,
                      preview (DWM thumbnails + close buttons), menu, tooltip,
                      dialogs (native prompt), glyphs, icon_cache, messages
    win32/            layered canvas, window query, icons, launcher, shortcut
                      (.lnk via IShellLinkW + Windows Installer), system (autostart,
                      single instance), mouse hook, coordinate util
  assets/             i18n/*.properties (21 bundles), themes (11 built-ins + THEMES.md), icons
  capabilities/       Tauri capability for the settings window
  tauri.conf.json     Tauri config (frontendDist = ../ui, withGlobalTauri)
ui/                   Settings window frontend (index.html, app.js, styles.css, logo, icons)
docs/
  DOCUMENTATION.md    Living documentation: business rules, architecture, gotchas
  THEMES.md           Theme authoring guide (same as src-tauri/assets/THEMES.md)
  themes/             Sample third-party theme package
  screenshots/        Screenshots of the port and one crop of the original for reference
```

## Build & run

Requirements: Windows 10/11 x64, Rust 1.85+ (MSVC toolchain), WebView2 Runtime
(installed by default on Windows 11).

```powershell
cd src-tauri
cargo build --release
.\target\release\CedroModernDock.exe
```

- Debug build: `cargo build` → `target\debug\CedroModernDock.exe`.
- Unit tests: `cargo test --lib` (107 tests: model/config, localization, themes,
  layout, rendering, text, positioning, etc.).
- Diagnostics (opt-in environment variables):
  - `CEDRO_DEBUG=1` writes `%TEMP%\cedro_dock_debug.log`.
  - `CEDRO_DUMP_DIR=<dir>` dumps rendered canvases (`dock_*.png`, `menu_*.png`,
    `preview_*.png`, `tooltip_*.png`).
- `tauri.conf.json` declares an NSIS bundle target; producing an installer requires
  the Tauri CLI (`npx @tauri-apps/cli build`).

The app stores its data in `%APPDATA%\CedroModernDock` (shared with the original
.NET app): `config.json`, `Themes\`, `iconsCache\`.

## Screenshots

| | |
|---|---|
| ![Dock (Givre theme, horizontal)](docs/screenshots/dock_horizontal_givre.png) | ![Dock (vertical)](docs/screenshots/dock_vertical_givre.png) |
| Dock with the Givre theme (horizontal) | Vertical dock |
| ![Context menu](docs/screenshots/context_menu_item.png) | ![Running app menu](docs/screenshots/context_menu_running_app.png) |
| Item context menu | Running app context menu |
| ![Preview popup](docs/screenshots/preview_popup_close.png) | ![Drag reorder](docs/screenshots/dock_drag_reorder.png) |
| Live DWM preview with close button | Drag-reorder feedback |
| ![Settings items](docs/screenshots/settings_items.png) | ![Themes](docs/screenshots/settings_themes.png) |
| Settings — Dock items | Settings — Themes gallery |
| ![Icons page](docs/screenshots/settings_icons.png) | ![Position page](docs/screenshots/settings_position_static.png) |
| Settings — Icons Customization | Settings — Dock Positioning (static) |
| ![Create theme](docs/screenshots/settings_create_theme_modal.png) | ![Add module](docs/screenshots/settings_add_module_modal.png) |
| Create theme from current settings | Add Windows Module |

## Credits & license

Based on [Cedro Modern Dock](https://github.com/arthurdeka/cedro-modern-dock) by
Cedro Software (Arthur Deka), licensed under GPL-3.0. This port keeps the same
license (GPL-3.0-only).
