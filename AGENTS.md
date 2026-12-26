# AGENTS.md

Cedro Modern Dock is a Rust/Tauri 2 port of a .NET/Avalonia Windows dock. It keeps the
original's look, 21 locales, theme package format and `%APPDATA%\CedroModernDock`
data layout while keeping the resident dock process around ~25 MB.

## Orientation

- `src-tauri/src/main.rs` routes two processes:
  - **Dock process** (no args): native Win32 layered window (`dock/`) rendered with
    tiny-skia + DirectWrite; Tauri is used only for the tray icon.
  - **Settings process** (`--settings`): short-lived Tauri + WebView2 window hosting
    `ui/`, spawned on demand and exits when its window closes.
- `src-tauri/src/` — `model.rs`/`config.rs` config model, `core.rs` mutations and
  persistence, `positioning.rs`, `localization.rs`, `theme/`, `theme_render.rs`,
  `render/`, `dock/` (UI, menus, previews, layout), `win32/` (Win32 integration),
  `settings.rs` (settings backend and Tauri commands).
- `ui/` — vanilla HTML/CSS/JS settings frontend (`app.js` state `S`, renders six pages,
  invokes Tauri commands).
- `src-tauri/assets/` — 21 `i18n/*.properties` bundles, embedded theme JSON, icons.
- `docs/DOCUMENTATION.md` — authoritative living documentation for business rules,
  architecture and pitfalls. Read it before changing behavior, positioning, menus,
  themes, config or Settings; update it whenever behavior or rules change.
  `docs/THEMES.md` documents the theme package format.
- `README.md` — user-facing features, measured memory numbers, build steps.

## Commands

- `cd src-tauri; cargo test --lib` — unit tests.
- `cd src-tauri; cargo build` / `cargo build --release` — debug/release binary
  (`CedroModernDock.exe`).
- `node --check ui/app.js` — syntax-check the settings frontend.
- Live runs share `%APPDATA%\CedroModernDock\config.json` with the original app, so
  back up config before live testing and restore it afterwards. An already-running
  `CedroModernDock` process means the single-instance guard applies; use an isolated
  `APPDATA` for a child smoke test when needed.
- Diagnostics: `CEDRO_DEBUG=1` logs to `%TEMP%\cedro_dock_debug.log`;
  `CEDRO_DUMP_DIR=<dir>` dumps rendered canvases to PNGs.

## Rules of the road

- Preserve `config.json` compatibility: camelCase keys, polymorphic `@type` item
  tags, numeric enums (names accepted on read), tolerant loading and UTF-8 BOM.
  New fields need serde defaults so older configs still load.
- Coordinates are physical pixels; monitor and DPI handling lives in
  `win32/util.rs`. The dock is a `WS_CHILD` of the desktop's `SHELLDLL_DefView`: use
  `parent_client_origin` / `set_window_screen_rect`, never raw screen coordinates in
  `SetWindowPos`/`UpdateLayeredWindow`. Never call `SetWindowRgn` on the dock:
  per-pixel alpha is required.
- Keep the dock process lean: no WebView2, Direct2D or D3D in it; Settings stays in
  its own process.
- Dock and Settings communicate via `WM_APP_*` messages (`dock/messages.rs`) and
  reload `config.json` from disk on refresh. Hidden dock items stay in the model;
  map visual indices to model indices for drop, separator-insert and drag-reorder
  operations.
- Any new UI string belongs in all 21 `src-tauri/assets/i18n/messages_*.properties`
  bundles (English is the fallback, but add localized keys consistently). Menu glyphs
  are SVG path data in `dock/glyphs.rs` and, for Settings UI icons, `ui/app.js`.
- Keep `docs/DOCUMENTATION.md` current when behavior, data flow, integrations or
  business rules change.
