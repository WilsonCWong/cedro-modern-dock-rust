/* Cedro Modern Dock — Settings window frontend (vanilla JS, no bundler).
 * Talks to the Rust backend through Tauri commands (window.__TAURI__.core)
 * and receives state snapshots / navigation events. */
(function () {
  "use strict";

  const T = window.__TAURI__ || {};
  const invoke = T.core ? T.core.invoke : async () => { throw new Error("Tauri API unavailable"); };
  const listen = T.event ? T.event.listen : async () => () => {};

  // ---------------------------------------------------------------------
  // Glyphs (16x16, same geometry as the native dock menus)
  // ---------------------------------------------------------------------
  const G = {
    items: "M2.5 9.5 H13.5 A1 1 0 0 1 14.5 10.5 V12.5 A1 1 0 0 1 13.5 13.5 H2.5 A1 1 0 0 1 1.5 12.5 V10.5 A1 1 0 0 1 2.5 9.5 Z M4.5 9.5 V6.5 M8 9.5 V4.5 M11.5 9.5 V6.5",
    icons: "M2.5 2.5 H7 V7 H2.5 Z M9 2.5 H13.5 V7 H9 Z M2.5 9 H7 V13.5 H2.5 Z M9 9 H13.5 V13.5 H9 Z",
    dock: "M3.5 4.5 H12.5 A2 2 0 0 1 14.5 6.5 V9.5 A2 2 0 0 1 12.5 11.5 H3.5 A2 2 0 0 1 1.5 9.5 V6.5 A2 2 0 0 1 3.5 4.5 Z",
    theme: "M8 2 A6 6 0 1 0 8 14 C9.2 14 9.6 13 9 12 C8.4 11 9 10 10.2 10 H12 A2 2 0 0 0 14 8 A6 6 0 0 0 8 2 Z M5.2 7.4 L5.21 7.4 M7.4 4.9 L7.41 4.9 M10.4 5.6 L10.41 5.6",
    position: "M8 2 V14 M2 8 H14 M6 4 L8 2 L10 4 M6 12 L8 14 L10 12 M4 6 L2 8 L4 10 M12 6 L14 8 L12 10",
    settings: "M8 5.6 A2.4 2.4 0 1 1 8 10.4 A2.4 2.4 0 1 1 8 5.6 Z M8 1.5 V3.5 M8 12.5 V14.5 M1.5 8 H3.5 M12.5 8 H14.5 M3.4 3.4 L4.8 4.8 M11.2 11.2 L12.6 12.6 M3.4 12.6 L4.8 11.2 M11.2 4.8 L12.6 3.4",
    addProgram: "M3.5 2.5 H12.5 A1 1 0 0 1 13.5 3.5 V12.5 A1 1 0 0 1 12.5 13.5 H3.5 A1 1 0 0 1 2.5 12.5 V3.5 A1 1 0 0 1 3.5 2.5 Z M8 5.5 V10.5 M5.5 8 H10.5",
    addFolder: "M2.5 4.5 A1 1 0 0 1 3.5 3.5 H6.5 L8 5 H12.5 A1 1 0 0 1 13.5 6 V12 A1 1 0 0 1 12.5 13 H3.5 A1 1 0 0 1 2.5 12 Z M8 7 V11 M6 9 H10",
    addModule: "M2.5 2.5 H7 V7 H2.5 Z M9 2.5 H13.5 V7 H9 Z M2.5 9 H7 V13.5 H2.5 Z M11.25 9 V13.5 M9 11.25 H13.5",
    separator: "M8 2.5 V13.5 M5 5.5 L3 8 L5 10.5 M11 5.5 L13 8 L11 10.5",
    remove: "M3 4.5 H13 M6.5 4.5 V3 H9.5 V4.5 M4.5 4.5 L5.2 13 H10.8 L11.5 4.5 M7 7 V10.5 M9 7 V10.5",
    arrowUp: "M8 13 V3 M4 7 L8 3 L12 7",
    arrowDown: "M8 3 V13 M4 9 L8 13 L12 9",
    import: "M8 2.5 V10 M4.5 6.5 L8 10 L11.5 6.5 M2.5 11 V13 A0.5 0.5 0 0 0 3 13.5 H13 A0.5 0.5 0 0 0 13.5 13 V11",
    export: "M8 10 V2.5 M4.5 6 L8 2.5 L11.5 6 M2.5 11 V13 A0.5 0.5 0 0 0 3 13.5 H13 A0.5 0.5 0 0 0 13.5 13 V11",
    refresh: "M13 8 A5 5 0 1 1 11.5 4.5 M11.5 1.8 V4.5 H8.8",
    create: "M8 2 L9.5 6.5 L14 8 L9.5 9.5 L8 14 L6.5 9.5 L2 8 L6.5 6.5 Z",
    check: "M3 8.5 L6.5 12 L13 4.5",
    openLocation: "M2.5 4.5 A1 1 0 0 1 3.5 3.5 H6.5 L8 5 H12.5 A1 1 0 0 1 13.5 6 V12 A1 1 0 0 1 12.5 13 H3.5 A1 1 0 0 1 2.5 12 Z",
    dots: "M5.5 4 h.01 M10.5 4 h.01 M5.5 8 h.01 M10.5 8 h.01 M5.5 12 h.01 M10.5 12 h.01",
    plus: "M8 3 V13 M3 8 H13",
  };

  function icon(name, size) {
    const s = size || 16;
    return `<svg viewBox="0 0 16 16" width="${s}" height="${s}" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="${G[name] || ""}"/></svg>`;
  }

  const PRESET_COLORS = ["#000000", "#1e1e1e", "#3c3c3c", "#787878", "#ffffff", "#14325a", "#00508c", "#006450", "#3c5a14", "#784600", "#8c1e28", "#5a285a"];

  const PAGES = [
    { key: "settings.tab.items", fallback: "Dock items", glyph: "items" },
    { key: "settings.tab.iconsCustomization", fallback: "Icons Customization", glyph: "icons" },
    { key: "settings.tab.dockCustomization", fallback: "Dock Customization", glyph: "dock" },
    { key: "settings.tab.themes", fallback: "Themes", glyph: "theme" },
    { key: "settings.tab.dockPositioning", fallback: "Dock Positioning", glyph: "position" },
    { key: "settings.tab.general", fallback: "General", glyph: "settings" },
  ];

  // ---------------------------------------------------------------------
  // State
  // ---------------------------------------------------------------------
  let S = null;
  let page = 0;
  let selectedIndex = -1;
  let drag = null;
  let scrollMemory = { content: 0, items: 0 };

  function esc(v) {
    return String(v == null ? "" : v).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
  }
  function t(key, fallback) {
    if (S && S.strings && Object.prototype.hasOwnProperty.call(S.strings, key)) return S.strings[key];
    return fallback != null ? fallback : key;
  }
  function fmt(template, args) {
    return String(template).replace(/\{(\d+)\}/g, (m, i) => (args[Number(i)] != null ? String(args[Number(i)]) : m));
  }
  function $(id) { return document.getElementById(id); }

  // ---------------------------------------------------------------------
  // Rendering
  // ---------------------------------------------------------------------
  function render() {
    if (!S) return;
    const app = $("app");
    if (app) {
      const content = app.querySelector(".content");
      if (content) scrollMemory.content = content.scrollTop;
      const list = app.querySelector(".items-list");
      if (list) scrollMemory.items = list.scrollTop;
    }
    if (selectedIndex >= S.items.length) selectedIndex = S.items.length - 1;
    if (selectedIndex < -1) selectedIndex = -1;

    const nav = PAGES.map((p, i) =>
      `<button class="nav-item ${i === page ? "selected" : ""}" data-nav="${i}">${icon(p.glyph)}<span>${esc(t(p.key, p.fallback))}</span></button>`
    ).join("");

    let body = "";
    if (page === 0) body = pageItems();
    else if (page === 1) body = pageIcons();
    else if (page === 2) body = pageAppearance();
    else if (page === 3) body = pageThemes();
    else if (page === 4) body = pagePosition();
    else body = pageGeneral();

    app.innerHTML = `
      <div class="shell">
        <aside class="sidebar">
          <div class="brand">
            <img src="logo.png" alt="" />
            <div><div class="name">Cedro Modern Dock</div><div class="ver">${esc(t("settings.general.version", ""))}</div></div>
          </div>
          <nav class="nav">${nav}</nav>
          <div class="sidebar-footer">
            <div class="sidebar-docks">
              <label>${esc(t("settings.docks.label", "Dock"))}</label>
              <div class="dock-picker-row">
                <select id="sel-dock">${dockOptions()}</select>
                <button class="btn icon mini" id="btn-add-dock" title="${esc(t("settings.docks.add", "Add dock"))}" aria-label="${esc(t("settings.docks.add", "Add dock"))}">${icon("plus", 14)}</button>
                <button class="btn icon mini danger" id="btn-remove-dock" title="${esc(t("settings.docks.remove", "Remove dock"))}" aria-label="${esc(t("settings.docks.remove", "Remove dock"))}" ${S.canRemoveDock ? "" : "disabled"}>${icon("remove", 14)}</button>
              </div>
              <div class="dock-scope-helper">${esc(t("settings.docks.scope.helper", "Items, appearance, positioning and behavior apply to the selected dock. Language, startup and themes are shared."))}</div>
            </div>
            <label>${esc(t("settings.language.label", "Language"))}</label>
            <select id="lang-side">${languageOptions()}</select>
          </div>
        </aside>
        <main class="content"><div class="page">${body}</div></main>
      </div>`;

    bindCommon();
    const contentEl = app.querySelector(".content");
    if (contentEl) contentEl.scrollTop = scrollMemory.content;
    const listEl = app.querySelector(".items-list");
    if (listEl) listEl.scrollTop = scrollMemory.items;

    try { document.title = t("settings.window.title", "Settings"); } catch (e) { /* ignore */ }
  }

  function languageOptions() {
    return S.languages.map((l, i) => `<option value="${i}" ${i === S.languageIndex ? "selected" : ""}>${esc(l.native)}</option>`).join("");
  }

  function dockLabel(d) {
    return fmt(t("settings.docks.name", "Dock {0}"), [d.number]);
  }

  function dockOptions() {
    const docks = S.docks || [];
    return docks
      .map((d) => `<option value="${d.id}" ${d.id === S.selectedDockId ? "selected" : ""}>${esc(dockLabel(d))}</option>`)
      .join("");
  }

  function sliderCard(id, title, helper, min, max, value, step, unit) {
    const unitText = unit || " px";
    return `
      <div class="card">
        <div class="row">
          <div class="col"><div class="card-title">${esc(title)}</div><div class="helper">${esc(helper)}</div></div>
          <div class="value" id="val-${id}">${value}${unitText}</div>
        </div>
        <input type="range" id="sl-${id}" min="${min}" max="${max}" step="${step || 1}" value="${value}" />
      </div>`;
  }

  function swatchesHtml(selectedHex, context) {
    const sel = String(selectedHex || "").toLowerCase();
    return PRESET_COLORS.map((c) => `<button class="swatch ${c.toLowerCase() === sel ? "selected" : ""}" style="background:${c}" data-swatch="${context}" data-color="${c}" title="${c}"></button>`).join("");
  }

  // ------------------------------- Page 0: Dock items -------------------------------
  function pageItems() {
    const rows = S.items.map((it, i) => {
      const hiddenOnDock = it.kind === "settings" && !!S.hideSettingsItem;
      const detail = [it.detail, hiddenOnDock ? t("settings.items.hiddenOnDock", "Hidden on dock") : ""].filter(Boolean).join(" · ");
      return `
      <div class="item-row ${i === selectedIndex ? "selected" : ""}${hiddenOnDock ? " hidden-on-dock" : ""}" data-row="${i}">
        <span class="handle"><svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M5.5 4 h.01 M10.5 4 h.01 M5.5 8 h.01 M10.5 8 h.01 M5.5 12 h.01 M10.5 12 h.01"/></svg></span>
        <img src="${it.icon || "icons/folder.png"}" alt="" draggable="false" />
        <div class="col"><div class="label">${esc(it.label)}</div>${detail ? `<div class="detail">${esc(detail)}</div>` : ""}</div>
      </div>`;
    }).join("");
    const canUp = selectedIndex > 0;
    const canDown = selectedIndex >= 0 && selectedIndex < S.items.length - 1;
    const canRemove = selectedIndex >= 0 && !!S.items[selectedIndex] && S.items[selectedIndex].canRemove;
    return `
      <h1 class="page-title">${esc(t("settings.tab.items", "Dock items"))}</h1>
      <p class="page-subtitle">${esc(t("settings.items.subtitle", "Programs, folders and shortcuts shown in the dock."))}</p>
      <div class="toolbar">
        <button class="btn accent" data-action="add-program">${icon("addProgram")}<span>${esc(t("settings.icons.addProgram", "Add Program"))}</span></button>
        <button class="btn" data-action="add-folder">${icon("addFolder")}<span>${esc(t("settings.icons.addFolder", "Add Folder"))}</span></button>
        <button class="btn" data-action="add-module">${icon("addModule")}<span>${esc(t("settings.icons.addWindowsModule", "Add Windows Module"))}</span></button>
        <button class="btn" data-action="add-separator">${icon("separator")}<span>${esc(t("settings.icons.addSeparator", "Separator"))}</span></button>
      </div>
      <div class="card items-card">
        <div class="items-list-wrap">
          <div class="items-list" id="items-list">${rows}</div>
          <div class="drop-indicator" id="drop-indicator"></div>
        </div>
        <div class="items-footer">
          <div class="helper">${esc(t("settings.items.hint", "Drag rows to reorder them. You can also right-click the dock, or drop files and shortcuts on it."))}</div>
          <button class="btn icon" id="btn-up" ${canUp ? "" : "disabled"} title="${esc(t("settings.icons.moveUp", "Move Item Up"))}">${icon("arrowUp")}</button>
          <button class="btn icon" id="btn-down" ${canDown ? "" : "disabled"} title="${esc(t("settings.icons.moveDown", "Move Item Down"))}">${icon("arrowDown")}</button>
          <button class="btn danger" id="btn-remove" ${canRemove ? "" : "disabled"}>${icon("remove")}<span>${esc(t("settings.icons.removeSelected", "Remove Selected Item"))}</span></button>
        </div>
      </div>`;
  }

  // ------------------------------- Page 1: Icons -------------------------------
  function pageIcons() {
    const tintExtra = S.tintIcons ? `
      <div class="col" style="gap:6px;margin-top:4px;">
        <div class="swatches">${swatchesHtml(S.tintColor.hex, "tint")}</div>
        <div class="colorrow">
          <div class="colorbox" id="tint-colorbox" style="background:${S.tintColor.hex}"></div>
          <button class="btn" id="btn-custom-tint">${esc(t("settings.customColor", "Custom..."))}</button>
        </div>
      </div>` : "";
    return `
      <h1 class="page-title">${esc(t("settings.tab.iconsCustomization", "Icons Customization"))}</h1>
      <p class="page-subtitle">${esc(t("settings.iconsPage.subtitle", "Size, spacing and color of the icons."))}</p>
      ${sliderCard("iconSize", t("settings.iconsCustomization.size.title", "Icons Size"), t("settings.iconsCustomization.size.helper", ""), 16, 80, S.iconSize, 1, " px")}
      ${sliderCard("iconSpacing", t("settings.iconsCustomization.spacing.title", "Spacing Between Icons"), t("settings.iconsCustomization.spacing.helper", ""), 0, 20, S.iconSpacing, 1, " px")}
      <div class="card">
        <div class="row">
          <div class="col"><div class="card-title">${esc(t("settings.iconsCustomization.tint.title", "Color Icons"))}</div><div class="helper">${esc(t("settings.iconsCustomization.tint.helper", ""))}</div></div>
          <label class="toggle"><input type="checkbox" id="cb-tintIcons" ${S.tintIcons ? "checked" : ""}/><span class="track"></span></label>
        </div>
        ${tintExtra}
      </div>`;
  }

  // ------------------------------- Page 2: Appearance -------------------------------
  function pageAppearance() {
    const notice = S.themeOverrideNotice ? `
      <div class="info-bar">
        ${icon("theme")}
        <div class="text">${esc(S.themeOverrideNotice)}</div>
        <button class="btn link" id="btn-goto-themes">${esc(t("settings.tab.themes", "Themes"))}</button>
      </div>` : "";
    const dis = (flag) => (flag ? "" : " disabled");
    return `
      <h1 class="page-title">${esc(t("settings.tab.dockCustomization", "Dock Customization"))}</h1>
      <p class="page-subtitle">${esc(t("settings.appearance.subtitle", "Background, transparency and shape of the dock bar."))}</p>
      ${notice}
      <div class="card${dis(S.canEditTransparency)}">
        <div class="row">
          <div class="col"><div class="card-title">${esc(t("settings.dockCustomization.transparency.title", "Dock Transparency"))}</div><div class="helper">${esc(t("settings.dockCustomization.transparency.helper", ""))}</div></div>
          <div class="value" id="val-transparency">${S.transparency} %</div>
        </div>
        <input type="range" id="sl-transparency" min="0" max="100" step="1" value="${S.transparency}" />
      </div>
      <div class="grid2">
        <div class="card${dis(S.canEditRounding)}">
          <div class="row">
            <div class="col"><div class="card-title">${esc(t("settings.dockCustomization.rounding.title", "Border Rounding"))}</div><div class="helper">${esc(t("settings.dockCustomization.rounding.helper", ""))}</div></div>
            <div class="value" id="val-borderRounding">${S.borderRounding} px</div>
          </div>
          <input type="range" id="sl-borderRounding" min="0" max="30" step="1" value="${S.borderRounding}" />
        </div>
        <div class="card${dis(S.canEditPadding)}">
          <div class="row">
            <div class="col"><div class="card-title">${esc(t("settings.dockCustomization.padding.title", "Dock Padding"))}</div><div class="helper">${esc(t("settings.dockCustomization.padding.helper", ""))}</div></div>
            <div class="value" id="val-dockPadding">${S.dockPadding} px</div>
          </div>
          <input type="range" id="sl-dockPadding" min="0" max="30" step="1" value="${S.dockPadding}" />
        </div>
      </div>
      <div class="card${dis(S.canEditDockColor)}">
        <div class="col"><div class="card-title">${esc(t("settings.dockCustomization.background.title", "Dock Background Color"))}</div><div class="helper">${esc(t("settings.dockCustomization.background.helper", ""))}</div></div>
        <div class="swatches">${swatchesHtml(S.dockColor.hex, "dock")}</div>
        <div class="colorrow">
          <div class="colorbox" id="dock-colorbox" style="background:${S.dockColor.hex}"></div>
          <button class="btn" id="btn-custom-dock">${esc(t("settings.customColor", "Custom..."))}</button>
        </div>
      </div>`;
  }

  // ------------------------------- Page 3: Themes -------------------------------
  function miniDock(tp) {
    const ind = (color) => tp.hasIndicator
      ? `<span style="display:block;width:${tp.indicatorWidth}px;height:${tp.indicatorHeight}px;border-radius:${tp.indicatorRadius}px;background:${tp.indicatorColor};"></span>`
      : "";
    const col = (color) => `<span class="mini-col"><span class="mini-icon" style="background:${color}"></span>${ind(color)}</span>`;
    const box = (color) => `<span class="mini-icon" style="background:${color};align-self:flex-start;"></span>`;
    const border = tp.borderColor ? `${tp.borderThickness}px solid ${tp.borderColor}` : "none";
    const hl = tp.highlight ? `<span style="position:absolute;left:1px;right:1px;top:1px;height:1px;border-radius:${tp.cornerRadius}px;background:${tp.highlight};pointer-events:none;"></span>` : "";
    return `<div class="theme-mini-dock" style="position:absolute;background:${tp.background};border:${border};border-radius:${tp.cornerRadius}px;box-shadow:${tp.shadow};">${hl}${col("#4C9AFF")}${col("#34C77B")}${box("#FFB547")}${box("#FF6B6B")}${box("#B07CFF")}</div>`;
  }

  function pageThemes() {
    const cards = S.themes.map((th) => {
      const tp = th.preview;
      const actions = th.isBuiltIn ? "" : `
        <div class="actions">
          <button class="btn mini icon" data-action="export-theme" data-id="${esc(th.id)}" title="${esc(t("settings.themes.export", "Export"))}">${icon("export", 14)}</button>
          <button class="btn danger mini icon" data-action="delete-theme" data-id="${esc(th.id)}" title="${esc(t("settings.themes.delete", "Delete"))}">${icon("remove", 14)}</button>
        </div>`;
      const badge = th.isActive ? `<div class="theme-badge">${icon("check")}<span>${esc(t("settings.themes.active", "Active"))}</span></div>` : "";
      const warnings = th.warnings ? `<div class="theme-warnings">${esc(th.warnings)}</div>` : "";
      const desc = th.description ? ` title="${esc(th.description)}"` : "";
      return `
        <div class="theme-card ${th.isActive ? "active" : ""}" data-theme-id="${esc(th.id)}"${desc}>
          <div class="theme-preview">${miniDock(tp)}${badge}</div>
          <div class="theme-meta">
            <div class="names"><div class="name">${esc(th.name)}</div><div class="byline">${esc(th.byline)}</div></div>
            ${actions}
          </div>
          ${warnings}
        </div>`;
    }).join("");
    const errors = S.themeErrors ? `
      <div class="warning-bar">
        <div class="title">${esc(t("settings.themes.errors", "Some installed themes could not be loaded:"))}</div>
        <div class="body">${esc(S.themeErrors)}</div>
      </div>` : "";
    return `
      <h1 class="page-title">${esc(t("settings.tab.themes", "Themes"))}</h1>
      <p class="page-subtitle">${esc(t("settings.themes.subtitle", "Change the whole look of the dock in one click. Themes made by other people can be imported as .cedrotheme or .zip files."))}</p>
      <div class="toolbar">
        <button class="btn accent" data-action="import-theme">${icon("import")}<span>${esc(t("settings.themes.import", "Import a theme..."))}</span></button>
        <button class="btn" data-action="create-theme">${icon("create")}<span>${esc(t("settings.themes.create", "Create from my settings"))}</span></button>
        <button class="btn" data-action="open-themes-folder">${icon("openLocation")}<span>${esc(t("settings.themes.openFolder", "Open themes folder"))}</span></button>
        <button class="btn" data-action="reload-themes">${icon("refresh")}<span>${esc(t("settings.themes.reload", "Refresh"))}</span></button>
      </div>
      ${errors}
      <div class="theme-gallery">${cards}</div>
      <div class="card authors-card">
        <div class="authors-icon">${icon("create")}</div>
        <div class="col" style="gap:4px;">
          <div class="card-title">${esc(t("settings.themes.authors.title", "Make your own theme"))}</div>
          <div class="helper">${esc(t("settings.themes.authors.helper", ""))}</div>
          <div class="mono" style="margin-top:4px;">${esc(S.themesFolder)}</div>
        </div>
      </div>`;
  }

  // ------------------------------- Page 4: Position -------------------------------
  function pagePosition() {
    const opt = (value, label, current) => `<option value="${value}" ${value === current ? "selected" : ""}>${esc(label)}</option>`;
    const vLabels = [t("settings.positioning.choice.top", "Top"), t("settings.positioning.choice.middle", "Middle"), t("settings.positioning.choice.down", "Down")];
    const hLabels = [t("settings.positioning.choice.left", "Left"), t("settings.positioning.choice.middle", "Middle"), t("settings.positioning.choice.right", "Right")];
    const monitors = S.monitors || [];
    const monitorOptions = monitors.map((m) => {
      const label = fmt(t("settings.positioning.monitor.display", "Display {0}"), [m.number]);
      const meta = [m.isPrimary ? t("settings.positioning.monitor.primary", "Primary") : null, `${m.width} × ${m.height}`].filter(Boolean).join(" · ");
      return `<option value="${esc(m.id)}" ${m.id === S.staticMonitor ? "selected" : ""}>${esc(`${label} (${meta})`)}</option>`;
    }).join("");
    const monitorCard = monitors.length === 0 ? "" : `
      <div class="card">
        <div class="row">
          <div class="col"><div class="card-title">${esc(t("settings.positioning.monitor.title", "Monitor"))}</div><div class="helper">${esc(t("settings.positioning.monitor.helper", "Choose which display the dock is placed on in static positioning."))}</div></div>
          <select id="sel-staticMonitor" style="min-width:230px;">${monitorOptions}</select>
        </div>
      </div>`;
    const staticCards = S.isStaticMode ? `
      ${monitorCard}
      <div class="card">
        <div class="card-title">${esc(t("settings.positioning.alignment.title", "Alignment"))}</div>
        <div class="align-grid">
          <span class="lbl">${esc(t("settings.positioning.alignment.vertical", "Vertical"))}</span>
          <select id="sel-verticalAnchor">${vLabels.map((l, i) => opt(i, l, S.verticalAnchor)).join("")}</select>
          <span class="gap"></span>
          <span class="lbl">${esc(t("settings.positioning.alignment.horizontal", "Horizontal"))}</span>
          <select id="sel-horizontalAnchor">${hLabels.map((l, i) => opt(i, l, S.horizontalAnchor)).join("")}</select>
        </div>
      </div>
      <div class="card">
        <div class="col"><div class="card-title">${esc(t("settings.positioning.spacing.title", "Screen Spacing"))}</div><div class="helper">${esc(t("settings.position.spacing.helper", "Distance between the dock and the screen edges, in pixels."))}</div></div>
        <div class="spacing-grid">
          ${spacingRow("topSpacing", t("settings.positioning.spacing.top", "Top"), S.topSpacing)}
          ${spacingRow("leftSpacing", t("settings.positioning.spacing.left", "Left"), S.leftSpacing)}
          ${spacingRow("rightSpacing", t("settings.positioning.spacing.right", "Right"), S.rightSpacing)}
          ${spacingRow("bottomSpacing", t("settings.positioning.spacing.down", "Down"), S.bottomSpacing)}
        </div>
      </div>` : `
      <div class="info-bar" style="align-items:flex-start;">
        <div class="col" style="gap:3px;"><div style="font-weight:600;">${esc(t("settings.positioning.dynamic.title", "Dynamic Positioning"))}</div><div class="text">${esc(t("settings.positioning.dynamic.helper", "Drag the dock freely on the screen to place it wherever you want."))}</div></div>
      </div>`;
    return `
      <h1 class="page-title">${esc(t("settings.tab.dockPositioning", "Dock Positioning"))}</h1>
      <p class="page-subtitle">${esc(t("settings.position.subtitle", "Where the dock sits on your screen."))}</p>
      <div class="card">
        <div class="col"><div class="card-title">${esc(t("settings.positioning.mode.title", "Positioning Mode"))}</div><div class="helper">${esc(t("settings.positioning.mode.helper", ""))}</div></div>
        <div class="radio-row">
          <label class="radio"><input type="radio" name="posmode" value="static" ${S.isStaticMode ? "checked" : ""}/>${esc(t("settings.positioning.mode.static", "Static positioning"))}</label>
          <label class="radio"><input type="radio" name="posmode" value="dynamic" ${!S.isStaticMode ? "checked" : ""}/>${esc(t("settings.positioning.mode.dynamic", "Dynamic positioning"))}</label>
        </div>
      </div>
      ${staticCards}`;
  }

  function spacingRow(field, label, value) {
    return `
      <span class="lbl">${esc(label)}</span>
      <input type="range" id="sl-${field}" min="0" max="100" step="1" value="${value}" />
      <span class="value" id="val-${field}">${value} px</span>`;
  }

  // ------------------------------- Page 5: General -------------------------------
  function toggleRow(id, title, helper) {
    return `
      <div class="toggle-row">
        <div class="col grow"><div class="card-title">${esc(title)}</div><div class="helper">${esc(helper)}</div></div>
        <label class="toggle"><input type="checkbox" id="${id}" ${S[id] ? "checked" : ""}/><span class="track"></span></label>
      </div>`;
  }

  function pageGeneral() {
    const discreet = S.isDiscreetMode ? `
      <div class="sub-settings">
        <div class="row"><span class="helper">${esc(t("settings.general.discreetMode.delay", "Idle delay"))}</span><span class="value" id="val-discreetModeDelay">${S.discreetModeDelay} ms</span></div>
        <input type="range" id="sl-discreetModeDelay" min="0" max="1000" step="50" value="${S.discreetModeDelay}" />
        <div class="row" style="margin-top:8px;"><span class="helper">${esc(t("settings.general.discreetMode.opacity", "Idle opacity"))}</span><span class="value" id="val-discreetModeOpacity">${S.discreetModeOpacity}%</span></div>
        <input type="range" id="sl-discreetModeOpacity" min="15" max="50" step="1" value="${S.discreetModeOpacity}" />
      </div>` : "";
    const langOptions = S.languages.map((l, i) => `<option value="${i}" ${i === S.languageIndex ? "selected" : ""}>${esc(l.native)}</option>`).join("");
    return `
      <h1 class="page-title">${esc(t("settings.tab.general", "General"))}</h1>
      <p class="page-subtitle">${esc(t("settings.general.subtitle", "Startup, behavior and language."))}</p>
      <div class="section-label">${esc(t("settings.general.application", "Application"))}</div>
      <div class="card">
        <div class="row">
          <div class="col"><div class="card-title">${esc(t("settings.language.label", "Language"))}</div><div class="helper">${esc(t("settings.general.language.helper", "Language of the dock and of this window."))}</div></div>
          <select id="sel-language" style="min-width:200px;">${langOptions}</select>
        </div>
      </div>
      <div class="card tight">
        ${toggleRow("isAutoStartEnabled", t("settings.general.startWithWindows", "Start with Windows"), t("settings.general.startWithWindows.helper", "Launch the dock when you sign in to Windows."))}
      </div>
      <div class="section-label">${esc(t("settings.general.thisDock", "Selected dock"))}</div>
      <div class="card tight">
        ${toggleRow("showUnpinnedRunningApps", t("settings.general.showUnpinnedRunningApps", "Show running programs that aren't pinned on the Dock"), t("settings.general.showUnpinned.helper", "Running apps that are not pinned appear after a separator, like the taskbar."))}
        <div class="divider"></div>
        ${toggleRow("isVerticalDock", t("settings.general.arrangeVertical", "Arrange Dock on the vertical"), t("settings.general.arrangeVertical.helper", "Stack the icons vertically, for a dock on the left or right edge."))}
        <div class="divider"></div>
        ${toggleRow("iconsLocked", t("settings.general.lockIcons", "Lock dock icons"), t("settings.general.lockIcons.helper", "When unlocked, drag icons directly on the dock to reorder them."))}
        <div class="divider"></div>
        ${toggleRow("hideSettingsItem", t("settings.general.hideSettingsItem", "Hide the Cedro settings item"), t("settings.general.hideSettingsItem.helper", "Access Settings from the system tray icon instead."))}
        <div class="divider"></div>
        ${toggleRow("isDiscreetMode", t("settings.general.discreetMode", "Discreet mode"), t("settings.general.discreetMode.helper", "Dim and slightly shrink the dock when it is not in use."))}
        ${discreet}
      </div>
      <div class="section-label">${esc(t("settings.general.about", "About"))}</div>
      <div class="card about-card">
        <img src="logo.png" alt="" />
        <div class="col grow" style="gap:3px;">
          <div style="font-weight:600;">${esc(t("settings.general.openSource", "Free and Open-Source Software"))}</div>
          <div class="helper">${esc(t("settings.general.version", ""))}</div>
          <div class="helper selectable" style="color:var(--text-2);">${esc(t("settings.general.repository", ""))}</div>
          <div class="helper selectable" style="color:var(--text-2);">${esc(t("settings.general.contact", ""))}</div>
        </div>
        <button class="btn" id="btn-ack">${esc(t("settings.general.acknowledgements", "Acknowledgements"))}</button>
      </div>`;
  }

  // ---------------------------------------------------------------------
  // Bindings
  // ---------------------------------------------------------------------
  let wakeTimer = 0;
  function wake() {
    if (wakeTimer) return;
    wakeTimer = setTimeout(() => {
      wakeTimer = 0;
      invoke("settings_wake").catch(() => {});
    }, 400);
  }

  function bindCommon() {
    document.querySelectorAll("[data-nav]").forEach((el) => {
      el.addEventListener("click", () => {
        page = Number(el.getAttribute("data-nav"));
        scrollMemory.content = 0;
        render();
      });
    });
    const ls = $("lang-side");
    if (ls) ls.addEventListener("change", () => setLanguage(Number(ls.value)));
    const l2 = $("sel-language");
    if (l2) l2.addEventListener("change", () => setLanguage(Number(l2.value)));

    const sd = $("sel-dock");
    if (sd) sd.addEventListener("change", async () => {
      try {
        S = await invoke("settings_select_dock", { dockId: Number(sd.value) });
        selectedIndex = -1;
        scrollMemory.content = 0;
        render();
      } catch (e) {
        console.error("dock selection failed", e);
      }
    });
    const addDock = $("btn-add-dock");
    if (addDock) addDock.addEventListener("click", async () => {
      try {
        S = await invoke("settings_add_dock");
        selectedIndex = -1;
        scrollMemory.content = 0;
        render();
      } catch (e) {
        console.error("add dock failed", e);
      }
    });
    const removeDock = $("btn-remove-dock");
    if (removeDock) removeDock.addEventListener("click", async () => {
      if (!S.canRemoveDock) return;
      const dockId = S.selectedDockId;
      const d = (S.docks || []).find((x) => x.id === dockId);
      const ok = await confirmModal(
        fmt(t("settings.docks.remove.title", 'Remove "{0}"?'), [d ? dockLabel(d) : ""]),
        t("settings.docks.remove.message", "The dock and its items are removed. Other docks are not affected."),
        t("settings.docks.remove.confirm", "Remove"),
        t("dialog.cancel", "Cancel"),
        true
      );
      if (!ok) return;
      try {
        S = await invoke("settings_remove_dock", { dockId });
        selectedIndex = -1;
        scrollMemory.content = 0;
        render();
      } catch (e) {
        console.error("remove dock failed", e);
      }
    });

    document.querySelectorAll("[data-action]").forEach((el) => {
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        onAction(el.getAttribute("data-action"), el);
      });
    });

    bindSlider("iconSize", "iconSize", (v) => `${v} px`);
    bindSlider("iconSpacing", "iconSpacing", (v) => `${v} px`);
    bindSlider("transparency", "transparency", (v) => `${v} %`);
    bindSlider("borderRounding", "borderRounding", (v) => `${v} px`);
    bindSlider("dockPadding", "dockPadding", (v) => `${v} px`);
    bindSlider("topSpacing", "topSpacing", (v) => `${v} px`);
    bindSlider("leftSpacing", "leftSpacing", (v) => `${v} px`);
    bindSlider("rightSpacing", "rightSpacing", (v) => `${v} px`);
    bindSlider("bottomSpacing", "bottomSpacing", (v) => `${v} px`);
    bindSlider("discreetModeDelay", "discreetModeDelay", (v) => `${v} ms`);
    bindSlider("discreetModeOpacity", "discreetModeOpacity", (v) => `${v}%`);

    bindToggle("cb-tintIcons", "tintIcons", true);
    bindToggle("isAutoStartEnabled", "isAutoStartEnabled", false);
    bindToggle("showUnpinnedRunningApps", "showUnpinnedRunningApps", false);
    bindToggle("isVerticalDock", "isVerticalDock", false);
    bindToggle("iconsLocked", "iconsLocked", false);
    bindToggle("hideSettingsItem", "hideSettingsItem", false);
    bindToggle("isDiscreetMode", "isDiscreetMode", true);

    const vl = $("sel-verticalAnchor");
    if (vl) vl.addEventListener("change", () => update("verticalAnchor", Number(vl.value)));
    const hl = $("sel-horizontalAnchor");
    if (hl) hl.addEventListener("change", () => update("horizontalAnchor", Number(hl.value)));
    const sm = $("sel-staticMonitor");
    if (sm) sm.addEventListener("change", () => update("staticMonitor", sm.value));

    document.querySelectorAll('input[name="posmode"]').forEach((el) => {
      el.addEventListener("change", () => {
        if (!el.checked) return;
        S.isStaticMode = el.value === "static";
        update("isStaticMode", S.isStaticMode);
        render();
      });
    });

    document.querySelectorAll("[data-swatch]").forEach((el) => {
      el.addEventListener("click", () => {
        const ctx = el.getAttribute("data-swatch");
        const color = el.getAttribute("data-color");
        if (ctx === "dock") setDockColor(color);
        else if (ctx === "tint") setTintColor(color);
      });
    });
    const cd = $("btn-custom-dock");
    if (cd) cd.addEventListener("click", () => pickColor(S.dockColor.hex, setDockColor));
    const ct = $("btn-custom-tint");
    if (ct) ct.addEventListener("click", () => pickColor(S.tintColor.hex, setTintColor));

    const gotoThemes = $("btn-goto-themes");
    if (gotoThemes) gotoThemes.addEventListener("click", () => { page = 3; scrollMemory.content = 0; render(); });

    const ack = $("btn-ack");
    if (ack) ack.addEventListener("click", showAcknowledgements);

    bindItemsPage();
    bindThemeCards();
  }

  function bindSlider(id, field, format) {
    const el = $("sl-" + id);
    if (!el) return;
    el.addEventListener("input", () => {
      const v = Number(el.value);
      S[field] = v;
      const label = $("val-" + id);
      if (label) label.textContent = format(v);
      invoke("settings_update", { field, value: v }).catch(() => {});
      wake();
    });
  }

  function bindToggle(id, field, needsRender) {
    const el = $(id);
    if (!el) return;
    el.addEventListener("change", () => {
      S[field] = el.checked;
      invoke("settings_update", { field, value: el.checked }).catch(() => {});
      wake();
      if (needsRender) render();
    });
  }

  function update(field, value) {
    S[field] = value;
    invoke("settings_update", { field, value }).catch(() => {});
    wake();
  }

  function setDockColor(hex) {
    S.dockColor = { hex: hex.toLowerCase(), rgb: hexToRgb(hex) };
    invoke("settings_update", { field: "dockColor", value: hex }).catch(() => {});
    wake();
    updateColorUi("dock", hex);
  }
  function setTintColor(hex) {
    S.tintColor = { hex: hex.toLowerCase(), rgb: hexToRgb(hex) };
    invoke("settings_update", { field: "tintColor", value: hex }).catch(() => {});
    wake();
    updateColorUi("tint", hex);
  }
  function updateColorUi(ctx, hex) {
    const box = $(ctx + "-colorbox");
    if (box) box.style.background = hex;
    document.querySelectorAll(`[data-swatch="${ctx}"]`).forEach((sw) => {
      sw.classList.toggle("selected", sw.getAttribute("data-color").toLowerCase() === hex.toLowerCase());
    });
  }
  function hexToRgb(hex) {
    const h = String(hex).replace("#", "");
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
  }

  // ------------------------------- Items list bindings -------------------------------
  function bindItemsPage() {
    const list = $("items-list");
    if (!list) return;
    const rows = () => Array.from(list.querySelectorAll(".item-row"));
    rows().forEach((row) => {
      row.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        const idx = Number(row.getAttribute("data-row"));
        selectedIndex = idx;
        rows().forEach((r) => r.classList.toggle("selected", Number(r.getAttribute("data-row")) === idx));
        const up = $("btn-up"), down = $("btn-down"), rm = $("btn-remove");
        if (up) up.disabled = !(idx > 0);
        if (down) down.disabled = !(idx >= 0 && idx < S.items.length - 1);
        if (rm) rm.disabled = !(S.items[idx] && S.items[idx].canRemove);
        drag = { from: idx, startY: e.clientY, active: false, gap: null, row, pointerId: e.pointerId };
        try { list.setPointerCapture(e.pointerId); } catch (err) { /* ignore */ }
        e.preventDefault();
      });
      row.addEventListener("pointermove", (e) => {
        if (!drag || drag.pointerId !== e.pointerId) return;
        if (!drag.active) {
          if (Math.abs(e.clientY - drag.startY) < 4) return;
          drag.active = true;
          drag.row.classList.add("dragging");
        }
        const listRect = list.getBoundingClientRect();
        const y = e.clientY - listRect.top + list.scrollTop;
        const resolved = resolveGap(y);
        drag.gap = resolved.gap;
        const ind = $("drop-indicator");
        if (ind) {
          ind.style.display = "block";
          ind.style.top = Math.round(resolved.gapY - list.scrollTop) + "px";
        }
      });
      const finish = (e) => {
        if (!drag || drag.pointerId !== e.pointerId) return;
        const d = drag;
        drag = null;
        const ind = $("drop-indicator");
        if (ind) ind.style.display = "none";
        if (d.row) d.row.classList.remove("dragging");
        try { list.releasePointerCapture(e.pointerId); } catch (err) { /* ignore */ }
        if (d.active && d.gap != null && d.gap !== d.from) {
          invoke("settings_move_item", { fromIndex: d.from, toGapIndex: d.gap }).then((snap) => {
            S = snap;
            // Mirror DockModel.MoveItem: moving down shifts the final slot left by one.
            const finalIndex = d.gap > d.from ? d.gap - 1 : d.gap;
            selectedIndex = finalIndex;
            render();
          }).catch(() => {});
        }
      };
      row.addEventListener("pointerup", finish);
      row.addEventListener("pointercancel", finish);
    });

    const up = $("btn-up");
    if (up) up.addEventListener("click", () => {
      invoke("settings_move_item_up", { index: selectedIndex }).then((snap) => {
        S = snap;
        if (selectedIndex > 0) selectedIndex -= 1;
        render();
      }).catch(() => {});
    });
    const down = $("btn-down");
    if (down) down.addEventListener("click", () => {
      invoke("settings_move_item_down", { index: selectedIndex }).then((snap) => {
        S = snap;
        if (selectedIndex < S.items.length - 1) selectedIndex += 1;
        render();
      }).catch(() => {});
    });
    const rm = $("btn-remove");
    if (rm) rm.addEventListener("click", () => {
      if (selectedIndex < 0) return;
      invoke("settings_remove_item", { index: selectedIndex }).then((snap) => {
        S = snap;
        selectedIndex = -1;
        render();
      }).catch(() => {});
    });
  }

  // Resolve the pointer's Y (content coordinates of the list) into a gap index (0..Count)
  // plus the content-Y of that gap, splitting each row at its vertical midpoint.
  function resolveGap(y) {
    const list = $("items-list");
    if (!list) return { gap: 0, gapY: 0 };
    const listRect = list.getBoundingClientRect();
    const rows = Array.from(list.querySelectorAll(".item-row")).map((r) => {
      const rect = r.getBoundingClientRect();
      const top = rect.top - listRect.top + list.scrollTop;
      return { index: Number(r.getAttribute("data-row")), top, height: rect.height };
    }).sort((a, b) => a.index - b.index);
    if (rows.length === 0) return { gap: 0, gapY: 0 };
    if (y < rows[0].top) return { gap: rows[0].index, gapY: rows[0].top };
    for (const r of rows) {
      const bottom = r.top + r.height;
      if (y <= bottom) {
        const mid = r.top + r.height / 2;
        return y <= mid ? { gap: r.index, gapY: r.top } : { gap: r.index + 1, gapY: bottom };
      }
    }
    const last = rows[rows.length - 1];
    return { gap: Math.min(last.index + 1, S.items.length), gapY: last.top + last.height };
  }

  // ------------------------------- Theme cards -------------------------------
  function bindThemeCards() {
    document.querySelectorAll(".theme-card").forEach((card) => {
      card.addEventListener("click", (e) => {
        if (e.target.closest("button")) return;
        const id = card.getAttribute("data-theme-id");
        invoke("settings_apply_theme", { id }).then((snap) => { S = snap; render(); }).catch(() => {});
      });
    });
  }

  // ---------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------
  async function onAction(action, el) {
    try {
      if (action === "add-program") {
        const snap = await invoke("settings_add_program");
        S = snap; render();
      } else if (action === "add-folder") {
        const snap = await invoke("settings_add_folder");
        S = snap; render();
      } else if (action === "add-module") {
        showAddModule();
      } else if (action === "add-separator") {
        const after = selectedIndex >= 0 ? selectedIndex : null;
        const snap = await invoke("settings_add_separator", { afterIndex: after });
        S = snap;
        selectedIndex = after != null ? Math.min(after + 1, S.items.length - 1) : S.items.length - 1;
        render();
      } else if (action === "import-theme") {
        try {
          S = await invoke("settings_import_theme");
          render();
        } catch (e) {
          await messageModal(t("settings.themes.import.failed", "This theme could not be installed"), String(e), t("dialog.ok", "OK"));
        }
      } else if (action === "create-theme") {
        const name = await promptModal(
          t("settings.themes.create.title", "New theme"),
          t("settings.themes.create.message", "Name of the theme. It is created from the current look of the dock, in the themes folder, ready to edit."),
          t("settings.themes.create.default", "My theme"),
          t("settings.themes.create.ok", "Create"),
          t("dialog.cancel", "Cancel")
        );
        if (name && name.trim()) {
          try {
            S = await invoke("settings_create_theme", { name: name.trim() });
            render();
          } catch (e) {
            await messageModal(t("settings.themes.create.title", "New theme"), String(e), t("dialog.ok", "OK"));
          }
        }
      } else if (action === "open-themes-folder") {
        S = await invoke("settings_open_themes_folder");
        render();
      } else if (action === "reload-themes") {
        S = await invoke("settings_reload_themes");
        render();
      } else if (action === "export-theme") {
        const id = el.getAttribute("data-id");
        try {
          S = await invoke("settings_export_theme", { id });
          render();
        } catch (e) {
          await messageModal(t("settings.themes.export.failed", "Export failed"), String(e), t("dialog.ok", "OK"));
        }
      } else if (action === "delete-theme") {
        const id = el.getAttribute("data-id");
        const th = S.themes.find((x) => x.id === id);
        if (!th) return;
        const ok = await confirmModal(
          fmt(t("settings.themes.delete.title", 'Delete "{0}"?'), [th.name]),
          t("settings.themes.delete.message", "The theme folder is removed from your computer. If it is the active theme, the dock goes back to the Cedro theme."),
          t("settings.themes.delete", "Delete"),
          t("dialog.cancel", "Cancel"),
          true
        );
        if (!ok) return;
        try {
          S = await invoke("settings_delete_theme", { id });
          render();
        } catch (e) {
          await messageModal(t("settings.themes.delete.failed", "Delete failed"), String(e), t("dialog.ok", "OK"));
        }
      }
    } catch (e) {
      console.error("action failed", action, e);
    } finally {
      wake();
    }
  }

  async function setLanguage(index) {
    try {
      S = await invoke("settings_set_language", { languageIndex: index });
      // Keep the selection on the same row when possible.
      render();
      try {
        if (T.window && T.window.getCurrentWindow) {
          await T.window.getCurrentWindow().setTitle(t("settings.window.title", "Settings"));
        }
      } catch (e) { /* title update is best-effort */ }
    } catch (e) {
      console.error("language change failed", e);
    }
  }

  // ---------------------------------------------------------------------
  // Modals
  // ---------------------------------------------------------------------
  function modalRoot() { return $("modal-root"); }

  function openModal(inner, setup) {
    const root = modalRoot();
    root.innerHTML = `<div class="modal-backdrop"><div class="modal">${inner}</div></div>`;
    const backdrop = root.querySelector(".modal-backdrop");
    const modal = root.querySelector(".modal");
    const onKey = (e) => {
      if (e.key === "Escape") { e.preventDefault(); cancel(); }
      else if (e.key === "Enter" && setup && setup.onEnter) { e.preventDefault(); setup.onEnter(); }
    };
    const close = () => { root.innerHTML = ""; document.removeEventListener("keydown", onKey, true); };
    const cancel = () => {
      try { if (setup && setup.onCancel) setup.onCancel(); } finally { close(); }
    };
    document.addEventListener("keydown", onKey, true);
    backdrop.addEventListener("mousedown", (e) => { if (e.target === backdrop) cancel(); });
    if (setup) setup.bind(modal, close, cancel);
    return { modal, close };
  }

  function promptModal(title, message, initial, okText, cancelText) {
    return new Promise((resolve) => {
      let settled = false;
      let okFn = null;
      const finish = (v, close) => { if (settled) return; settled = true; resolve(v); close(); };
      const html = `
        <h2>${esc(title)}</h2>
        <p>${esc(message)}</p>
        <input type="text" id="modal-input" value="${esc(initial || "")}" spellcheck="false" autocomplete="off" />
        <div class="modal-actions">
          <button class="btn" id="modal-cancel">${esc(cancelText)}</button>
          <button class="btn accent" id="modal-ok">${esc(okText)}</button>
        </div>`;
      openModal(html, {
        bind(modal, close) {
          const input = modal.querySelector("#modal-input");
          okFn = () => finish(input.value, close);
          modal.querySelector("#modal-ok").addEventListener("click", okFn);
          modal.querySelector("#modal-cancel").addEventListener("click", () => finish(null, close));
          setTimeout(() => { input.focus(); input.select(); }, 30);
        },
        onEnter() { if (okFn) okFn(); },
        onCancel() { finish(null, () => {}); },
      });
    });
  }

  function confirmModal(title, message, okText, cancelText, danger) {
    return new Promise((resolve) => {
      let settled = false;
      let okFn = null;
      const finish = (v, close) => { if (settled) return; settled = true; resolve(v); close(); };
      const html = `
        <h2>${esc(title)}</h2>
        <p>${esc(message)}</p>
        <div class="modal-actions">
          <button class="btn" id="modal-cancel">${esc(cancelText)}</button>
          <button class="btn ${danger ? "danger" : "accent"}" id="modal-ok">${esc(okText)}</button>
        </div>`;
      openModal(html, {
        bind(modal, close) {
          okFn = () => finish(true, close);
          modal.querySelector("#modal-ok").addEventListener("click", okFn);
          modal.querySelector("#modal-cancel").addEventListener("click", () => finish(false, close));
          setTimeout(() => { const b = modal.querySelector("#modal-ok"); if (b) b.focus(); }, 30);
        },
        onEnter() { if (okFn) okFn(); },
        onCancel() { finish(false, () => {}); },
      });
    });
  }

  function messageModal(title, message, okText) {
    return new Promise((resolve) => {
      let settled = false;
      let okFn = null;
      const finish = (close) => { if (settled) return; settled = true; resolve(); close(); };
      const html = `
        <h2>${esc(title)}</h2>
        <p style="white-space:pre-wrap;">${esc(message)}</p>
        <div class="modal-actions"><button class="btn accent" id="modal-ok">${esc(okText)}</button></div>`;
      openModal(html, {
        bind(modal, close) {
          okFn = () => finish(close);
          modal.querySelector("#modal-ok").addEventListener("click", okFn);
          setTimeout(() => { const b = modal.querySelector("#modal-ok"); if (b) b.focus(); }, 30);
        },
        onEnter() { if (okFn) okFn(); },
        onCancel() { finish(() => {}); },
      });
    });
  }

  function showAddModule() {
    const modules = [
      { id: "start", icon: "icons/start_menu.png", key: "windowsModule.startMenu", fb: "Start Menu" },
      { id: "mypc", icon: "icons/my_computer.png", key: "windowsModule.myComputer", fb: "My Computer" },
      { id: "trash", icon: "icons/trash.png", key: "windowsModule.recycleBin", fb: "Recycle Bin" },
      { id: "ctrlpnl", icon: "icons/control.png", key: "windowsModule.controlPanel", fb: "Control Panel" },
      { id: "pconfig", icon: "icons/windows_settings.png", key: "windowsModule.settings", fb: "Settings" },
    ];
    let selected = -1;
    const list = modules.map((m, i) => `<div class="modal-list-row" data-mod="${i}"><img src="${m.icon}" alt=""/><span>${esc(t(m.key, m.fb))}</span></div>`).join("");
    const html = `
      <h2>${esc(t("windowsModule.modal.title", "Add Windows Module"))}</h2>
      <p>${esc(t("windowsModule.modal.subtitle", "Pick a native Windows destination to add to the dock."))}</p>
      <div class="modal-list" id="mod-list">${list}</div>
      <div class="modal-actions">
        <button class="btn" id="modal-cancel">${esc(t("dialog.cancel", "Cancel"))}</button>
        <button class="btn accent" id="modal-add" disabled>${esc(t("windowsModule.modal.addSelected", "Add Selected Module"))}</button>
      </div>`;
    let closeFn = null;
    openModal(html, {
      bind(modal, close) {
        closeFn = close;
        modal.querySelectorAll(".modal-list-row").forEach((row) => {
          row.addEventListener("click", () => {
            selected = Number(row.getAttribute("data-mod"));
            modal.querySelectorAll(".modal-list-row").forEach((r) => r.classList.toggle("selected", r === row));
            modal.querySelector("#modal-add").disabled = false;
          });
          row.addEventListener("dblclick", () => modal.querySelector("#modal-add").click());
        });
        modal.querySelector("#modal-cancel").addEventListener("click", () => close());
        modal.querySelector("#modal-add").addEventListener("click", async () => {
          if (selected < 0) return;
          const id = modules[selected].id;
          close();
          try {
            const snap = await invoke("settings_add_module", { module: id });
            S = snap; render();
          } catch (e) { console.error(e); }
        });
      },
      onEnter() { const btn = modalRoot().querySelector("#modal-add"); if (btn && !btn.disabled) btn.click(); },
      onCancel() {},
    });
  }

  function showAcknowledgements() {
    const items = [
      "Tauri 2 — application shell, tray icon and settings window",
      "WebView2 — settings window rendering",
      "tiny-skia — software 2D rendering of the dock bar and menus",
      "DirectWrite / Direct2D — native text rendering",
      "windows-rs — Win32, DWM thumbnails and shell integration",
      "image — PNG/JPEG/WebP/BMP/GIF decoding and icon encoding",
      "zip / flate2 — theme package (.cedrotheme) handling",
      "serde / serde_json — configuration persistence",
    ];
    const html = `
      <h2>${esc(t("acknowledgements.title", "Acknowledgements"))}</h2>
      <p>${esc(t("acknowledgements.subtitle", "Libraries and frameworks used by Cedro Modern Dock."))}</p>
      <div class="section-label" style="margin:4px 0 0;">${esc(t("acknowledgements.sectionTitle", "Libraries & Frameworks"))}</div>
      <ul class="a11y-list selectable">${items.map((s) => `<li><span>•</span><span>${esc(s)}</span></li>`).join("")}</ul>
      <div class="modal-actions"><button class="btn accent" id="modal-ok">${esc(t("dialog.ok", "OK"))}</button></div>`;
    openModal(html, {
      bind(modal, close) {
        modal.querySelector("#modal-ok").addEventListener("click", () => close());
        setTimeout(() => { const b = modal.querySelector("#modal-ok"); if (b) b.focus(); }, 20);
      },
      onEnter() { const btn = modalRoot().querySelector("#modal-ok"); if (btn) btn.click(); },
      onCancel() {},
    });
  }

  // Native color dialog via <input type="color">.
  function pickColor(currentHex, onPick) {
    const input = document.createElement("input");
    input.type = "color";
    input.value = /^#[0-9a-fA-F]{6}$/.test(currentHex) ? currentHex : "#000000";
    input.style.cssText = "position:fixed;left:-100px;top:-100px;width:1px;height:1px;opacity:0;";
    document.body.appendChild(input);
    let last = input.value;
    input.addEventListener("input", () => { last = input.value; onPick(last); });
    input.addEventListener("change", () => { onPick(input.value); input.remove(); });
    input.addEventListener("blur", () => { setTimeout(() => input.remove(), 500); });
    input.click();
  }

  // ---------------------------------------------------------------------
  // Boot
  // ---------------------------------------------------------------------
  async function boot() {
    try {
      S = await invoke("settings_get_state");
    } catch (e) {
      document.getElementById("app").innerHTML = `<div style="padding:24px;color:#f66;">Failed to load settings: ${esc(e)}</div>`;
      return;
    }
    render();
    listen("state-changed", (event) => {
      S = event.payload;
      render();
    }).catch(() => {});
    listen("navigate", (event) => {
      const p = Number(event.payload);
      if (p >= 0 && p < PAGES.length) {
        page = p;
        scrollMemory.content = 0;
        render();
      }
    }).catch(() => {});
    // Keep the dock awake while the user interacts with settings.
    ["pointermove", "pointerdown", "keydown", "wheel"].forEach((ev) => document.addEventListener(ev, wake, { passive: true }));
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
  else boot();
})();
