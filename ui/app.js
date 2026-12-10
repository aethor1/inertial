import { createFavicon, createIcon } from "./icons.js";
import { closeMenu, openMenu } from "./menu.js";
import { IS_MAC, keyLabel } from "./platform.js";
import {
  closeOverlay,
  initPanels,
  isOverlayOpen,
  openBookmarks,
  openDownloads,
  openHistory,
  openMods,
  openPalette,
  openPromptDialog,
  openSettings,
  openWorkspaceDialog,
  syncPanelsDownloads,
  syncPanelsMods,
  syncPanelsState
} from "./panels.js";

let state = null;
let modsList = [];
let sidebarWidth = 256;
let dragTabId = null;
let dragFolderId = null;
let layoutRaf = 0;
let splitRaf = 0;
let lastLayoutKey = "";
let lastSplitKey = "null";
let lastSplitRenderKey = "";
let lastGlanceKey = "";
let glanceReturnFocusEl = null;
let peekHideTimer = 0;
let lastPower = { onBattery: false, batterySaver: false, percent: 100 };

let wsThemeEl = null;
let lastThemeMode = "";
let lastThemeCss = "";
let themeAccent = "#6d8cff";
let themeAccentFg = "#0b0e14";
let themeGradCss = "linear-gradient(145deg, #171b2e, #1f2544, #2a1f3d)";
let themeGrain = "0.22";

let lastWsHeaderIcon = "";
let lastWsHeaderName = "";
let lastWsHeaderAgent = null;
let lastAnnouncedWorkspaceId = null;

let lastToolbarHasTab = null;
let lastToolbarUrlText = "";
let lastToolbarUrlIcon = "";
let lastToolbarPlaceholder = null;
let lastToolbarUrlTitle = "";
let lastToolbarCompact = null;
let lastToolbarSplit = null;

const tabRowMap = new Map();
const folderBlockMap = new Map();
const essentialMap = new Map();
const wsDotMap = new Map();

let tabById = new Map();
let lastVisibleTreeItems = [];
let lastEssentialEls = [];
let lastWsDotEls = [];
let currentRovingTreeEl = null;
let currentRovingEssEl = null;
let currentRovingDotEl = null;

let regularDropzoneEl = null;

const colorSchemeQuery = window.matchMedia("(prefers-color-scheme: dark)");
const reducedMotionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");

const el = {
  hotzone: document.getElementById("compact-hotzone"),
  sidebar: document.getElementById("sidebar"),
  sidebarResizer: document.getElementById("sidebar-resizer"),
  wsHeaderBtn: document.getElementById("workspace-header-btn"),
  wsIcon: document.getElementById("workspace-icon"),
  wsName: document.getElementById("workspace-name"),
  wsChevron: document.getElementById("workspace-chevron"),
  agentPill: document.getElementById("agent-pill"),
  btnNewFolder: document.getElementById("btn-new-folder"),
  essentials: document.getElementById("essentials-section"),
  tabsScroll: document.getElementById("tabs-scroll"),
  pinned: document.getElementById("pinned-section"),
  folders: document.getElementById("folders-section"),
  tabsDivider: document.getElementById("tabs-divider"),
  regular: document.getElementById("regular-section"),
  newTabBtn: document.getElementById("new-tab-btn"),
  newTabIcon: document.getElementById("new-tab-icon"),
  wsDots: document.getElementById("workspace-dots"),
  btnMods: document.getElementById("btn-mods"),
  btnTaskmgr: document.getElementById("btn-taskmgr"),
  btnSettings: document.getElementById("btn-settings"),
  btnBack: document.getElementById("btn-back"),
  btnForward: document.getElementById("btn-forward"),
  btnReload: document.getElementById("btn-reload"),
  btnBookmark: document.getElementById("btn-bookmark"),
  btnBookmarks: document.getElementById("btn-bookmarks"),
  urlBarBtn: document.getElementById("url-bar-btn"),
  urlBarIcon: document.getElementById("url-bar-icon"),
  urlBarText: document.getElementById("url-bar-text"),
  btnSplit: document.getElementById("btn-split"),
  btnCompact: document.getElementById("btn-compact"),
  content: document.getElementById("content"),
  splitLayer: document.getElementById("split-layer"),
  glanceLayer: document.getElementById("glance-layer"),
  liveAnnouncer: document.getElementById("live-announcer")
};

function send(msg) {
  if (window.inertial && typeof window.inertial.send === "function") {
    return window.inertial.send(msg);
  }
  return Promise.resolve(null);
}

function activeWorkspaceObj() {
  if (!state) return null;
  return state.workspaces.find((w) => w.id === state.activeWorkspace) || state.workspaces[0] || null;
}

function activeTabObj() {
  if (!state || !state.activeTab) return null;
  return tabById.get(state.activeTab) || state.tabs.find((t) => t.id === state.activeTab) || null;
}

function workspaceTabs(wsId) {
  if (!state) return [];
  return state.tabs.filter((t) => t.workspace === wsId);
}

function resolveThemeMode(mode) {
  if (mode === "light" || mode === "dark") return mode;
  return colorSchemeQuery.matches ? "dark" : "light";
}

function ensureThemeStyleEl() {
  if (wsThemeEl && wsThemeEl.isConnected) return wsThemeEl;
  wsThemeEl = document.getElementById("ws-theme");
  if (!wsThemeEl) {
    wsThemeEl = document.createElement("style");
    wsThemeEl.id = "ws-theme";
    const cssLink = document.head.querySelector('link[rel="stylesheet"]');
    if (cssLink && cssLink.nextSibling) {
      document.head.insertBefore(wsThemeEl, cssLink.nextSibling);
    } else if (cssLink) {
      document.head.appendChild(wsThemeEl);
    } else {
      const firstMod = document.head.querySelector("style[data-mod]");
      document.head.insertBefore(wsThemeEl, firstMod || null);
    }
  }
  return wsThemeEl;
}

function parseColorRgb(colorStr) {
  const s = String(colorStr || "").trim();
  const hex = s.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (hex) {
    const h = hex[1].length === 3
      ? hex[1][0] + hex[1][0] + hex[1][1] + hex[1][1] + hex[1][2] + hex[1][2]
      : hex[1];
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
  }
  const rgb = s.match(/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i);
  if (rgb) {
    return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3])];
  }
  return null;
}

function relativeLuminance(rgb) {
  const lin = rgb.map((c) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
}

function computeContrastFg(colorStr) {
  const rgb = parseColorRgb(colorStr);
  if (!rgb) return "#ffffff";
  const l = relativeLuminance(rgb);
  const whiteRatio = 1.05 / (l + 0.05);
  const darkRgb = [11, 14, 20];
  const darkL = relativeLuminance(darkRgb);
  const darkRatio = (l + 0.05) / (darkL + 0.05);
  if (whiteRatio >= darkRatio) {
    return whiteRatio >= 4.5 ? "#ffffff" : "#000000";
  }
  return darkRatio >= 4.5 ? "#0b0e14" : "#000000";
}

function syncThemeStyle() {
  const css = `:root{--accent:${themeAccent};--accent-fg:${themeAccentFg};--ws-gradient:${themeGradCss};--grain:${themeGrain};--sidebar-width:${Math.round(sidebarWidth)}px}`;
  if (css === lastThemeCss) return;
  lastThemeCss = css;
  ensureThemeStyleEl().textContent = css;
}

function refreshModAccentContrast() {
  const computedAccent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim();
  const nextFg = computeContrastFg(computedAccent || themeAccent);
  if (nextFg !== themeAccentFg) {
    themeAccentFg = nextFg;
    syncThemeStyle();
  }
}

function applyTheme(ws) {
  if (!ws || !ws.theme) return;
  const { accent, gradient, grain, mode } = ws.theme;
  const nextMode = resolveThemeMode(mode);
  if (nextMode !== lastThemeMode) {
    lastThemeMode = nextMode;
    document.documentElement.dataset.theme = nextMode;
  }
  themeAccent = accent || "#6d8cff";
  themeAccentFg = computeContrastFg(themeAccent);
  const stops = Array.isArray(gradient) && gradient.length ? gradient : ["#171b2e", "#222844"];
  themeGradCss = stops.length === 1
    ? `linear-gradient(145deg, ${stops[0]}, ${stops[0]})`
    : `linear-gradient(145deg, ${stops.join(", ")})`;
  themeGrain = String(typeof grain === "number" ? Math.max(0, Math.min(1, grain)) : 0.2);
  syncThemeStyle();
  refreshModAccentContrast();
}

function syncBatterySaverClass() {
  const settings = state?.settings || {};
  const behaviour = settings.batterySaverBehaviour || "auto";
  const reduceAnims = settings.reduceAnimationsOnBatterySaver !== false;
  const effectiveSaver = behaviour === "always"
    ? true
    : behaviour === "never"
      ? false
      : Boolean(lastPower?.batterySaver);
  document.body.classList.toggle("battery-saver", effectiveSaver && reduceAnims);
}

function applyMods(mods) {
  modsList = Array.isArray(mods) ? mods : [];
  const enabledMap = new Map();
  for (const mod of modsList) {
    if (mod && mod.enabled && mod.file) {
      enabledMap.set(mod.file, mod.css || "");
    }
  }
  const existing = document.head.querySelectorAll("style[data-mod]");
  for (const node of existing) {
    const file = node.getAttribute("data-mod");
    if (!enabledMap.has(file)) {
      node.remove();
    }
  }
  for (const [file, css] of enabledMap.entries()) {
    let styleEl = null;
    for (const node of document.head.querySelectorAll("style[data-mod]")) {
      if (node.getAttribute("data-mod") === file) {
        styleEl = node;
        break;
      }
    }
    if (!styleEl) {
      styleEl = document.createElement("style");
      styleEl.setAttribute("data-mod", file);
      document.head.appendChild(styleEl);
    }
    if (styleEl.textContent !== css) {
      styleEl.textContent = css;
    }
  }
  refreshModAccentContrast();
  syncPanelsMods(modsList);
}

function menuCoversContent(menuRoot, r) {
  const margin = 8;
  return [...menuRoot.querySelectorAll(".menu-panel")].some((panel) => {
    const p = panel.getBoundingClientRect();
    return p.left - margin < r.x + r.width && p.right + margin > r.x &&
      p.top - margin < r.y + r.height && p.bottom + margin > r.y;
  });
}

function clipRectLeft(r, minX) {
  if (!r || r.width <= 0 || r.height <= 0) return null;
  if (r.x >= minX) return r;
  const shift = minX - r.x;
  const width = r.width - shift;
  if (width <= 0) return null;
  return { x: minX, y: r.y, width, height: r.height };
}

function flushLayout(force = false) {
  if (layoutRaf) {
    cancelAnimationFrame(layoutRaf);
    layoutRaf = 0;
  }
  const rect = el.content.getBoundingClientRect();
  const compact = Boolean(state?.compact);
  const peeking = compact && document.body.classList.contains("sidebar-peek");
  const minX = peeking
    ? Math.round(sidebarWidth + 16)
    : compact
      ? Math.round(el.hotzone.getBoundingClientRect().width)
      : -Infinity;
  let contentRect = {
    x: Math.round(rect.x),
    y: Math.round(rect.y),
    width: Math.round(rect.width),
    height: Math.round(rect.height)
  };
  if (compact) {
    const clipped = clipRectLeft(contentRect, minX);
    if (clipped) contentRect = clipped;
  }
  const overlayRoot = document.getElementById("overlay-root");
  const menuRoot = document.getElementById("menu-root");
  const overlayOpen = Boolean(
    (overlayRoot && !overlayRoot.hidden) ||
    (menuRoot && !menuRoot.hidden && menuCoversContent(menuRoot, contentRect))
  );
  const splitRects = {};
  if (!el.splitLayer.hidden) {
    for (const pane of el.splitLayer.querySelectorAll(".split-pane[data-tab-id]")) {
      const body = pane.querySelector(".split-pane-body");
      if (!body) continue;
      const b = body.getBoundingClientRect();
      const raw = {
        x: Math.round(b.x),
        y: Math.round(b.y),
        width: Math.round(b.width),
        height: Math.round(b.height)
      };
      const finalRect = compact ? clipRectLeft(raw, minX) : (raw.width > 0 && raw.height > 0 ? raw : null);
      if (finalRect) {
        splitRects[pane.dataset.tabId] = finalRect;
      }
    }
  }
  let glanceRect = null;
  if (!el.glanceLayer.hidden) {
    const body = el.glanceLayer.querySelector(".glance-body");
    if (body) {
      const b = body.getBoundingClientRect();
      const raw = {
        x: Math.round(b.x),
        y: Math.round(b.y),
        width: Math.round(b.width),
        height: Math.round(b.height)
      };
      if (raw.width > 0 && raw.height > 0) {
        glanceRect = compact ? clipRectLeft(raw, minX) : raw;
      }
    }
  }
  const key = JSON.stringify([
    Math.round(sidebarWidth),
    compact,
    overlayOpen,
    contentRect,
    splitRects,
    glanceRect
  ]);
  if (!force && key === lastLayoutKey) return;
  lastLayoutKey = key;
  send({
    cmd: "ui.layout",
    sidebarWidth: Math.round(sidebarWidth),
    compact,
    overlayOpen,
    contentRect,
    splitRects,
    glanceRect
  });
}

function reportLayout(force = false) {
  if (layoutRaf) cancelAnimationFrame(layoutRaf);
  layoutRaf = requestAnimationFrame(() => flushLayout(force));
}

function openSplitWithLayout(layout) {
  if (!state) return;
  const tabs = workspaceTabs(state.activeWorkspace);
  if (tabs.length < 2) return;
  if (state.split && state.split.tabIds.length >= 2) {
    const validIds = state.split.tabIds.filter((id) => tabById.get(id)?.workspace === state.activeWorkspace);
    if (validIds.length >= 2) {
      if (layout === "grid" && validIds.length < Math.min(4, tabs.length)) {
        const seen = new Set(validIds);
        const targetCount = Math.min(4, tabs.length);
        const lastIdx = Math.max(0, tabs.findIndex((t) => t.id === validIds[validIds.length - 1]));
        for (let step = 1; step <= tabs.length && validIds.length < targetCount; step++) {
          const candidate = tabs[(lastIdx + step) % tabs.length];
          if (!seen.has(candidate.id)) {
            seen.add(candidate.id);
            validIds.push(candidate.id);
          }
        }
      }
      send({ cmd: "split.open", tabIds: validIds, layout });
      return;
    }
  }
  const activeIdx = Math.max(0, tabs.findIndex((t) => t.id === state.activeTab));
  const count = layout === "grid" ? Math.min(4, tabs.length) : 2;
  const tabIds = [];
  for (let i = 0; i < count; i++) {
    tabIds.push(tabs[(activeIdx + i) % tabs.length].id);
  }
  send({ cmd: "split.open", tabIds, layout });
}

function reconcileList(parent, nodes, beforeNode = null, startNode = null) {
  const wanted = new Set(nodes);
  let cur = startNode ? startNode.nextElementSibling : parent.firstElementChild;
  while (cur && cur !== beforeNode) {
    const next = cur.nextElementSibling;
    if (!wanted.has(cur)) {
      parent.removeChild(cur);
    }
    cur = next;
  }
  cur = startNode ? startNode.nextElementSibling : parent.firstElementChild;
  for (let i = 0; i < nodes.length; i++) {
    const node = nodes[i];
    if (cur !== node) {
      parent.insertBefore(node, cur || beforeNode);
    } else {
      cur = cur.nextElementSibling;
    }
  }
}

function setRovingTreeEl(target) {
  if (currentRovingTreeEl === target) {
    if (target && target.tabIndex !== 0) target.tabIndex = 0;
    return;
  }
  if (currentRovingTreeEl) {
    currentRovingTreeEl.tabIndex = -1;
  }
  currentRovingTreeEl = target || null;
  if (currentRovingTreeEl) {
    currentRovingTreeEl.tabIndex = 0;
  }
}

function setRovingEssEl(target) {
  if (currentRovingEssEl === target) {
    if (target && target.tabIndex !== 0) target.tabIndex = 0;
    return;
  }
  if (currentRovingEssEl) {
    currentRovingEssEl.tabIndex = -1;
  }
  currentRovingEssEl = target || null;
  if (currentRovingEssEl) {
    currentRovingEssEl.tabIndex = 0;
  }
}

function setRovingDotEl(target) {
  if (currentRovingDotEl === target) {
    if (target && target.tabIndex !== 0) target.tabIndex = 0;
    return;
  }
  if (currentRovingDotEl) {
    currentRovingDotEl.tabIndex = -1;
  }
  currentRovingDotEl = target || null;
  if (currentRovingDotEl) {
    currentRovingDotEl.tabIndex = 0;
  }
}

function findFallbackFocus(prevList, removedEl, nextList, container) {
  if (!nextList.length) return null;
  const prevIdx = prevList.indexOf(removedEl);
  if (prevIdx >= 0) {
    for (let i = prevIdx + 1; i < prevList.length; i++) {
      if (container.contains(prevList[i])) return prevList[i];
    }
    for (let i = prevIdx - 1; i >= 0; i--) {
      if (container.contains(prevList[i])) return prevList[i];
    }
  }
  return nextList[0];
}

function renderStaticIcons() {
  el.wsChevron.appendChild(createIcon("chevronDown"));
  el.btnNewFolder.appendChild(createIcon("folderPlus"));
  el.newTabIcon.appendChild(createIcon("plus"));
  el.btnMods.appendChild(createIcon("mods"));
  el.btnTaskmgr.appendChild(createIcon("activity"));
  el.btnSettings.appendChild(createIcon("settings"));
  el.btnBack.appendChild(createIcon("back"));
  el.btnForward.appendChild(createIcon("forward"));
  el.btnReload.appendChild(createIcon("reload"));
  el.btnBookmark.appendChild(createIcon("star"));
  el.btnBookmarks.appendChild(createIcon("book"));
  el.btnSplit.appendChild(createIcon("splitRow"));
  el.btnCompact.appendChild(createIcon("sidebar"));
}

function initTabSections() {
  regularDropzoneEl = document.createElement("div");
  regularDropzoneEl.className = "regular-dropzone";
  el.regular.appendChild(regularDropzoneEl);
}

function renderWorkspaceHeader(ws) {
  const icon = ws?.icon || "globe";
  const name = ws?.name || "Workspace";
  const agentEnabled = Boolean(state.agentEnabled);

  if (icon !== lastWsHeaderIcon) {
    lastWsHeaderIcon = icon;
    el.wsIcon.textContent = "";
    el.wsIcon.appendChild(createIcon(icon));
  }
  if (name !== lastWsHeaderName) {
    lastWsHeaderName = name;
    el.wsName.textContent = name;
  }
  if (agentEnabled !== lastWsHeaderAgent) {
    lastWsHeaderAgent = agentEnabled;
    el.agentPill.hidden = !agentEnabled;
  }
  if (ws && lastAnnouncedWorkspaceId !== null && ws.id !== lastAnnouncedWorkspaceId && el.liveAnnouncer) {
    el.liveAnnouncer.textContent = `Switched to ${name} workspace`;
  }
  lastAnnouncedWorkspaceId = ws?.id || null;
}

function openEssentialContextMenu(ess, x, y, anchorEl) {
  openMenu(
    [
      {
        label: "Open in Glance",
        icon: "eye",
        action: () => send({ cmd: "glance.open", url: ess.url })
      },
      { separator: true },
      {
        label: "Remove from Essentials",
        icon: "trash",
        danger: true,
        action: () => send({ cmd: "essential.remove", id: ess.id })
      }
    ],
    x,
    y,
    anchorEl
  );
}

function renderEssentials() {
  const activeEl = document.activeElement;
  const hadFocus = Boolean(activeEl && activeEl.classList?.contains("essential-tile") && el.essentials.contains(activeEl));

  const list = state.essentials || [];
  const active = activeTabObj();
  const activeUrl = active ? active.url : null;
  const seenIds = new Set();
  const desiredNodes = [];

  for (const ess of list) {
    seenIds.add(ess.id);
    const isActive = Boolean(activeUrl && activeUrl === ess.url);
    const title = ess.title || ess.url || "Essential";
    const favKey = ess.favicon ? `F:${ess.favicon}` : `T:${ess.title || ""}|${ess.url || ""}`;
    const sig = `${title}\0${ess.url || ""}\0${favKey}\0${isActive ? 1 : 0}`;

    let entry = essentialMap.get(ess.id);
    if (!entry) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "essential-tile";
      btn.dataset.essentialId = ess.id;
      btn.tabIndex = -1;
      entry = { btn, sig: "", favKey: "" };
      essentialMap.set(ess.id, entry);
    }

    if (entry.sig !== sig) {
      entry.sig = sig;
      entry.btn.title = title;
      entry.btn.setAttribute("aria-label", title);
      entry.btn.classList.toggle("active", isActive);
      if (entry.favKey !== favKey) {
        entry.favKey = favKey;
        entry.btn.textContent = "";
        entry.btn.appendChild(createFavicon(ess.favicon, ess.title, ess.url));
      }
    }
    desiredNodes.push(entry.btn);
  }

  for (const [id, entry] of essentialMap.entries()) {
    if (!seenIds.has(id)) {
      if (entry.btn.parentNode === el.essentials) {
        el.essentials.removeChild(entry.btn);
      }
      if (currentRovingEssEl === entry.btn) currentRovingEssEl = null;
      essentialMap.delete(id);
    }
  }

  reconcileList(el.essentials, desiredNodes);

  let nextRoving = null;
  if (hadFocus) {
    if (el.essentials.contains(activeEl)) {
      if (document.activeElement !== activeEl) activeEl.focus({ preventScroll: true });
      nextRoving = activeEl;
    } else {
      const fallback = findFallbackFocus(lastEssentialEls, activeEl, desiredNodes, el.essentials);
      if (fallback) {
        setRovingEssEl(fallback);
        fallback.focus();
      }
      nextRoving = fallback;
    }
  } else if (currentRovingEssEl && el.essentials.contains(currentRovingEssEl)) {
    nextRoving = currentRovingEssEl;
  } else {
    nextRoving = desiredNodes[0] || null;
  }

  setRovingEssEl(nextRoving);
  lastEssentialEls = desiredNodes;
}

function openTabContextMenu(tab, x, y, anchorEl) {
  const active = activeTabObj();
  const otherWorkspaces = state.workspaces.filter((w) => w.id !== tab.workspace);
  const wsFolders = state.folders.filter((f) => f.workspace === tab.workspace);

  const folderChildren = wsFolders.map((f) => ({
    label: f.name,
    icon: "folder",
    checked: tab.folder === f.id,
    action: () => {
      const wsTabs = workspaceTabs(tab.workspace);
      const idx = Math.max(0, wsTabs.findIndex((t) => t.id === tab.id));
      send({ cmd: "tab.move", id: tab.id, index: idx, folder: f.id });
    }
  }));
  if (tab.folder) {
    folderChildren.push({ separator: true });
    folderChildren.push({
      label: "Remove from folder",
      icon: "close",
      action: () => {
        const wsTabs = workspaceTabs(tab.workspace);
        const idx = Math.max(0, wsTabs.findIndex((t) => t.id === tab.id));
        send({ cmd: "tab.move", id: tab.id, index: idx, folder: null });
      }
    });
  }

  const alreadyEssential = (state.essentials || []).some((e) => e.url === tab.url);

  const items = [
    {
      label: tab.pinned ? "Unpin Tab" : "Pin Tab",
      icon: "pin",
      action: () => send({ cmd: "tab.pin", id: tab.id, pinned: !tab.pinned })
    },
    {
      label: "Add to Essentials",
      icon: "star",
      checked: alreadyEssential ? true : undefined,
      disabled: alreadyEssential,
      action: () => send({ cmd: "essential.add", tabId: tab.id })
    },
    { separator: true },
    {
      label: "Sleep Now",
      icon: "moon",
      disabled: tab.sleep === "discarded",
      action: () => send({ cmd: "tab.sleep", id: tab.id })
    },
    {
      label: "Wake Tab",
      icon: "sun",
      disabled: tab.sleep === "live",
      action: () => send({ cmd: "tab.wake", id: tab.id })
    },
    { separator: true },
    {
      label: "Split with Active Tab",
      icon: "splitRow",
      disabled: !active || active.id === tab.id,
      action: () => send({ cmd: "split.open", tabIds: [active.id, tab.id], layout: "row" })
    },
    {
      label: "Open in Glance",
      icon: "eye",
      action: () => send({ cmd: "glance.open", url: tab.url })
    }
  ];

  if (folderChildren.length && !tab.pinned) {
    items.push({
      label: "Move to Folder",
      icon: "folder",
      children: folderChildren
    });
  }

  if (otherWorkspaces.length) {
    items.push({
      label: "Move to Workspace",
      icon: "layers",
      children: otherWorkspaces.map((w) => ({
        label: w.name,
        icon: w.icon || "globe",
        action: () => send({ cmd: "tab.move", id: tab.id, index: 0, workspace: w.id, folder: null })
      }))
    });
  }

  items.push(
    { separator: true },
    {
      label: "Close Tab",
      icon: "close",
      danger: true,
      action: () => send({ cmd: "tab.close", id: tab.id })
    }
  );

  openMenu(items, x, y, anchorEl);
}

function openFolderContextMenu(folder, x, y, anchorEl) {
  const items = [
    {
      label: "Rename Folder",
      icon: "edit",
      action: () => {
        openPromptDialog({
          title: "Rename Folder",
          label: "Folder Name",
          value: folder.name,
          onSubmit: (nextName) => send({ cmd: "folder.update", id: folder.id, name: nextName })
        });
      }
    }
  ];

  if (!folder.parent) {
    items.push({
      label: "New Subfolder",
      icon: "folderPlus",
      action: () => {
        openPromptDialog({
          title: "New Subfolder",
          label: "Subfolder Name",
          placeholder: "Saved Articles, Notes...",
          submitLabel: "Create",
          onSubmit: (name) => send({
            cmd: "folder.create",
            name,
            workspace: state.activeWorkspace,
            parent: folder.id
          })
        });
      }
    });
  } else {
    items.push({
      label: "Move to Top Level",
      icon: "folder",
      action: () => send({ cmd: "folder.update", id: folder.id, parent: null })
    });
  }

  items.push(
    {
      label: folder.collapsed ? "Expand Folder" : "Collapse Folder",
      icon: folder.collapsed ? "chevronDown" : "chevronRight",
      action: () => send({ cmd: "folder.update", id: folder.id, collapsed: !folder.collapsed })
    },
    { separator: true },
    {
      label: "Delete Folder",
      icon: "trash",
      danger: true,
      action: () => send({ cmd: "folder.delete", id: folder.id })
    }
  );

  openMenu(items, x, y, anchorEl);
}

function buildTabAccessibleName(tab, displayTitle) {
  const parts = [];
  if (tab.loading) parts.push("loading");
  if (tab.audible) parts.push(tab.muted ? "muted" : "playing audio");
  if (tab.sleep === "throttled") {
    parts.push("sleeping");
  } else if (tab.sleep === "frozen") {
    parts.push("frozen, sleeping");
  } else if (tab.sleep === "discarded") {
    parts.push("discarded, sleeping");
  }
  return parts.length ? `${displayTitle}, ${parts.join(", ")}` : displayTitle;
}

function getOrUpdateTabRow(tab, isActive, inSplit, level) {
  const displayTitle = tab.title || tab.url || "New Tab";
  const sig = `${displayTitle}\0${tab.url || ""}\0${tab.favicon || ""}\0${tab.loading ? 1 : 0}\0${tab.audible ? 1 : 0}\0${tab.muted ? 1 : 0}\0${tab.sleep || ""}\0${isActive ? 1 : 0}\0${inSplit ? 1 : 0}\0${tab.pinned ? 1 : 0}\0${level}`;

  let entry = tabRowMap.get(tab.id);
  if (!entry) {
    const row = document.createElement("div");
    row.className = "tab-item";
    row.dataset.tabId = tab.id;
    row.draggable = true;
    row.setAttribute("role", "treeitem");
    row.tabIndex = -1;

    const mainEl = document.createElement("div");
    mainEl.className = "tab-main";

    const titleEl = document.createElement("span");
    titleEl.className = "tab-title";
    mainEl.appendChild(titleEl);

    const indicatorsEl = document.createElement("span");
    indicatorsEl.className = "tab-indicators";

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "tab-close";
    closeBtn.tabIndex = -1;
    closeBtn.appendChild(createIcon("close"));

    row.appendChild(mainEl);
    row.appendChild(closeBtn);

    entry = {
      row,
      mainEl,
      leadEl: null,
      titleEl,
      indicatorsEl,
      closeBtn,
      sig: "",
      leadKey: "",
      indKey: ""
    };
    tabRowMap.set(tab.id, entry);
  }

  if (entry.sig === sig) {
    return entry.row;
  }
  entry.sig = sig;

  const { row, mainEl, titleEl, indicatorsEl, closeBtn } = entry;
  row.classList.toggle("active", isActive);
  row.classList.toggle("in-split", inSplit);
  row.classList.toggle("sleep-frozen", tab.sleep === "frozen");
  row.classList.toggle("sleep-discarded", tab.sleep === "discarded");
  row.setAttribute("aria-selected", String(isActive));
  row.setAttribute("aria-level", String(level));
  row.setAttribute("aria-label", buildTabAccessibleName(tab, displayTitle));

  mainEl.title = `${tab.title || tab.url || "New Tab"}\n${tab.url || ""}`;

  const leadKey = tab.loading
    ? "L"
    : tab.favicon
      ? `F:${tab.favicon}`
      : `T:${tab.title || ""}|${tab.url || ""}`;
  if (entry.leadKey !== leadKey) {
    entry.leadKey = leadKey;
    let nextLead;
    if (tab.loading) {
      nextLead = document.createElement("span");
      nextLead.className = "tab-spinner";
      nextLead.setAttribute("aria-hidden", "true");
    } else {
      nextLead = createFavicon(tab.favicon, tab.title, tab.url);
    }
    if (entry.leadEl) {
      mainEl.replaceChild(nextLead, entry.leadEl);
    } else {
      mainEl.insertBefore(nextLead, titleEl);
    }
    entry.leadEl = nextLead;
  }

  if (titleEl.textContent !== displayTitle) {
    titleEl.textContent = displayTitle;
  }

  const indKey = `${tab.audible ? (tab.muted ? "M" : "A") : ""}|${tab.sleep || "live"}`;
  if (entry.indKey !== indKey) {
    entry.indKey = indKey;
    indicatorsEl.textContent = "";
    if (tab.audible) {
      const audio = document.createElement("span");
      audio.className = "tab-audio";
      audio.title = tab.muted ? "Muted: click to unmute" : "Playing audio: click to mute";
      audio.appendChild(createIcon(tab.muted ? "muted" : "volume"));
      indicatorsEl.appendChild(audio);
    }
    if (tab.sleep === "throttled") {
      const dot = document.createElement("span");
      dot.className = "sleep-dot throttled";
      dot.title = "Throttled";
      indicatorsEl.appendChild(dot);
    } else if (tab.sleep === "frozen") {
      const frz = document.createElement("span");
      frz.className = "sleep-frozen-icon";
      frz.title = "Frozen";
      frz.appendChild(createIcon("snowflake"));
      indicatorsEl.appendChild(frz);
    } else if (tab.sleep === "discarded") {
      const dot = document.createElement("span");
      dot.className = "sleep-dot discarded";
      dot.title = "Discarded";
      indicatorsEl.appendChild(dot);
    }

    if (indicatorsEl.childElementCount > 0) {
      if (indicatorsEl.parentNode !== mainEl) {
        mainEl.appendChild(indicatorsEl);
      }
    } else if (indicatorsEl.parentNode === mainEl) {
      mainEl.removeChild(indicatorsEl);
    }
  }

  const closeLabel = `Close ${tab.title || tab.url || "tab"}`;
  if (closeBtn.getAttribute("aria-label") !== closeLabel) {
    closeBtn.setAttribute("aria-label", closeLabel);
  }

  return row;
}

function getOrUpdateFolderBlock(folder, childFoldersMap, tabsByFolder, splitIdSet, isNested, visibleItems) {
  const childFolders = isNested ? [] : (childFoldersMap.get(folder.id) || []);
  const folderTabs = tabsByFolder.get(folder.id) || [];
  let nestedTabCount = 0;
  for (const cf of childFolders) {
    nestedTabCount += (tabsByFolder.get(cf.id) || []).length;
  }
  const totalCount = folderTabs.length + nestedTabCount;
  const collapsed = Boolean(folder.collapsed);
  const level = isNested ? 2 : 1;
  const sig = `${folder.name}\0${collapsed ? 1 : 0}\0${totalCount}\0${isNested ? 1 : 0}`;

  let entry = folderBlockMap.get(folder.id);
  if (!entry) {
    const block = document.createElement("div");
    block.className = "folder-block";
    block.dataset.folderId = folder.id;
    block.setAttribute("role", "none");

    const headerBtn = document.createElement("button");
    headerBtn.type = "button";
    headerBtn.className = "folder-row";
    headerBtn.dataset.folderId = folder.id;
    headerBtn.draggable = true;
    headerBtn.setAttribute("role", "treeitem");
    headerBtn.tabIndex = -1;

    const chevEl = document.createElement("span");
    chevEl.className = "folder-chevron";
    const iconEl = document.createElement("span");
    iconEl.className = "folder-icon";
    const nameEl = document.createElement("span");
    nameEl.className = "folder-name";
    const countEl = document.createElement("span");
    countEl.className = "folder-count";

    headerBtn.append(chevEl, iconEl, nameEl, countEl);
    block.appendChild(headerBtn);

    const childrenWrap = document.createElement("div");
    childrenWrap.className = "folder-children";
    childrenWrap.setAttribute("role", "group");

    entry = {
      block,
      headerBtn,
      chevEl,
      iconEl,
      nameEl,
      countEl,
      childrenWrap,
      sig: "",
      collapsed: null
    };
    folderBlockMap.set(folder.id, entry);
  }

  if (entry.sig !== sig) {
    entry.sig = sig;
    entry.block.classList.toggle("nested", isNested);
    entry.headerBtn.setAttribute("aria-expanded", String(!collapsed));
    entry.headerBtn.setAttribute("aria-level", String(level));
    entry.headerBtn.setAttribute("aria-label", `${folder.name}, ${totalCount} ${totalCount === 1 ? "tab" : "tabs"}`);
    entry.childrenWrap.setAttribute("aria-label", `${folder.name} tabs`);

    if (entry.collapsed !== collapsed) {
      entry.collapsed = collapsed;
      entry.chevEl.textContent = "";
      entry.chevEl.appendChild(createIcon(collapsed ? "chevronRight" : "chevronDown"));
      entry.iconEl.textContent = "";
      entry.iconEl.appendChild(createIcon(collapsed ? "folder" : "folderOpen"));
    }
    if (entry.nameEl.textContent !== folder.name) {
      entry.nameEl.textContent = folder.name;
    }
    const countStr = String(totalCount);
    if (entry.countEl.textContent !== countStr) {
      entry.countEl.textContent = countStr;
    }
  }

  visibleItems.push(entry.headerBtn);

  if (!collapsed) {
    const childNodes = [];
    for (const cf of childFolders) {
      childNodes.push(
        getOrUpdateFolderBlock(cf, childFoldersMap, tabsByFolder, splitIdSet, true, visibleItems)
      );
    }
    const childTabLevel = isNested ? 3 : 2;
    for (const t of folderTabs) {
      const row = getOrUpdateTabRow(t, state.activeTab === t.id, splitIdSet.has(t.id), childTabLevel);
      visibleItems.push(row);
      childNodes.push(row);
    }
    reconcileList(entry.childrenWrap, childNodes);
    if (entry.childrenWrap.parentNode !== entry.block) {
      entry.block.appendChild(entry.childrenWrap);
    }
  } else if (entry.childrenWrap.parentNode === entry.block) {
    entry.block.removeChild(entry.childrenWrap);
  }

  return entry.block;
}

function renderTabs() {
  const activeEl = document.activeElement;
  const hadTreeFocus = Boolean(
    activeEl &&
    activeEl.getAttribute?.("role") === "treeitem" &&
    el.tabsScroll.contains(activeEl)
  );

  const wsId = state.activeWorkspace;
  const wsTabs = [];
  const wsTabIds = new Set();
  for (const t of state.tabs) {
    if (t.workspace === wsId) {
      wsTabs.push(t);
      wsTabIds.add(t.id);
    }
  }

  const wsFolders = [];
  const folderIdSet = new Set();
  for (const f of state.folders || []) {
    if (f.workspace === wsId) {
      wsFolders.push(f);
      folderIdSet.add(f.id);
    }
  }

  const splitIdSet = state.split?.tabIds ? new Set(state.split.tabIds) : new Set();

  const pinnedTabs = [];
  const regularTabs = [];
  const tabsByFolder = new Map();
  for (const t of wsTabs) {
    if (t.pinned) {
      pinnedTabs.push(t);
    } else if (t.folder && folderIdSet.has(t.folder)) {
      let arr = tabsByFolder.get(t.folder);
      if (!arr) {
        arr = [];
        tabsByFolder.set(t.folder, arr);
      }
      arr.push(t);
    } else {
      regularTabs.push(t);
    }
  }

  const rootFolders = [];
  const childFoldersMap = new Map();
  for (const f of wsFolders) {
    if (f.parent && folderIdSet.has(f.parent)) {
      let arr = childFoldersMap.get(f.parent);
      if (!arr) {
        arr = [];
        childFoldersMap.set(f.parent, arr);
      }
      arr.push(f);
    } else {
      rootFolders.push(f);
    }
  }

  const visibleItems = [];

  const pinnedHidden = pinnedTabs.length === 0;
  if (el.pinned.hidden !== pinnedHidden) {
    el.pinned.hidden = pinnedHidden;
  }
  const pinnedNodes = [];
  for (const t of pinnedTabs) {
    const row = getOrUpdateTabRow(t, state.activeTab === t.id, splitIdSet.has(t.id), 1);
    visibleItems.push(row);
    pinnedNodes.push(row);
  }
  reconcileList(el.pinned, pinnedNodes);

  const foldersHidden = rootFolders.length === 0;
  if (el.folders.hidden !== foldersHidden) {
    el.folders.hidden = foldersHidden;
  }
  const folderNodes = [];
  for (const folder of rootFolders) {
    folderNodes.push(
      getOrUpdateFolderBlock(folder, childFoldersMap, tabsByFolder, splitIdSet, false, visibleItems)
    );
  }
  reconcileList(el.folders, folderNodes);

  const dividerHidden = pinnedHidden && foldersHidden;
  if (el.tabsDivider.hidden !== dividerHidden) {
    el.tabsDivider.hidden = dividerHidden;
  }

  const regularNodes = [];
  for (const t of regularTabs) {
    const row = getOrUpdateTabRow(t, state.activeTab === t.id, splitIdSet.has(t.id), 1);
    visibleItems.push(row);
    regularNodes.push(row);
  }
  reconcileList(el.regular, regularNodes, regularDropzoneEl);

  for (const [id, entry] of tabRowMap.entries()) {
    if (!wsTabIds.has(id)) {
      if (entry.row.parentNode) entry.row.parentNode.removeChild(entry.row);
      if (currentRovingTreeEl === entry.row) currentRovingTreeEl = null;
      tabRowMap.delete(id);
    }
  }

  for (const [id, entry] of folderBlockMap.entries()) {
    if (!folderIdSet.has(id)) {
      if (entry.block.parentNode) entry.block.parentNode.removeChild(entry.block);
      if (currentRovingTreeEl === entry.headerBtn) currentRovingTreeEl = null;
      folderBlockMap.delete(id);
    }
  }

  let nextRoving = null;
  if (hadTreeFocus) {
    if (el.tabsScroll.contains(activeEl)) {
      if (document.activeElement !== activeEl) activeEl.focus({ preventScroll: true });
      nextRoving = activeEl;
    } else {
      const fallback = findFallbackFocus(lastVisibleTreeItems, activeEl, visibleItems, el.tabsScroll);
      if (fallback) {
        setRovingTreeEl(fallback);
        fallback.focus();
      }
      nextRoving = fallback;
    }
  } else if (currentRovingTreeEl && el.tabsScroll.contains(currentRovingTreeEl)) {
    nextRoving = currentRovingTreeEl;
  } else {
    const activeRow = state.activeTab ? tabRowMap.get(state.activeTab)?.row : null;
    if (activeRow && el.tabsScroll.contains(activeRow)) {
      nextRoving = activeRow;
    } else {
      nextRoving = visibleItems[0] || null;
    }
  }

  setRovingTreeEl(nextRoving);
  lastVisibleTreeItems = visibleItems;
}

function renderWorkspaceDots() {
  const activeEl = document.activeElement;
  const hadFocus = Boolean(activeEl && activeEl.classList?.contains("ws-dot") && el.wsDots.contains(activeEl));

  const seenIds = new Set();
  const desiredNodes = [];
  let activeDotEl = null;

  for (const ws of state.workspaces) {
    seenIds.add(ws.id);
    const isActive = ws.id === state.activeWorkspace;
    const accent = ws.theme?.accent || "#6d8cff";
    const name = ws.name || "Workspace";
    const icon = ws.icon || "globe";
    const sig = `${name}\0${icon}\0${accent}\0${isActive ? 1 : 0}`;

    let entry = wsDotMap.get(ws.id);
    if (!entry) {
      const dot = document.createElement("button");
      dot.type = "button";
      dot.className = "ws-dot";
      dot.dataset.wsId = ws.id;
      dot.setAttribute("role", "radio");
      dot.tabIndex = -1;
      entry = { dot, sig: "", icon: "" };
      wsDotMap.set(ws.id, entry);
    }

    if (entry.sig !== sig) {
      entry.sig = sig;
      entry.dot.classList.toggle("active", isActive);
      entry.dot.style.setProperty("--dot-accent", accent);
      entry.dot.title = name;
      entry.dot.setAttribute("aria-label", `Switch to ${name} workspace`);
      entry.dot.setAttribute("aria-checked", String(isActive));
      if (entry.icon !== icon) {
        entry.icon = icon;
        entry.dot.textContent = "";
        entry.dot.appendChild(createIcon(icon));
      }
    }

    if (isActive) activeDotEl = entry.dot;
    desiredNodes.push(entry.dot);
  }

  for (const [id, entry] of wsDotMap.entries()) {
    if (!seenIds.has(id)) {
      if (entry.dot.parentNode === el.wsDots) el.wsDots.removeChild(entry.dot);
      if (currentRovingDotEl === entry.dot) currentRovingDotEl = null;
      wsDotMap.delete(id);
    }
  }

  reconcileList(el.wsDots, desiredNodes);

  let nextRoving = null;
  if (hadFocus) {
    if (el.wsDots.contains(activeEl)) {
      if (document.activeElement !== activeEl) activeEl.focus({ preventScroll: true });
      nextRoving = activeEl;
    } else {
      const fallback = findFallbackFocus(lastWsDotEls, activeEl, desiredNodes, el.wsDots);
      if (fallback) {
        setRovingDotEl(fallback);
        fallback.focus();
      }
      nextRoving = fallback;
    }
  } else {
    nextRoving = activeDotEl || desiredNodes[0] || null;
  }

  setRovingDotEl(nextRoving);
  lastWsDotEls = desiredNodes;
}

function formatUrlDisplay(tab) {
  const raw = tab?.url ? String(tab.url).trim() : "";
  if (!raw || raw === "https://start.inertial.local" || raw.startsWith("about:")) {
    return {
      text: "Search or enter URL",
      icon: "search",
      isPlaceholder: true,
      fullUrl: ""
    };
  }
  if (raw.startsWith("inertial://")) {
    return {
      text: raw,
      icon: "globe",
      isPlaceholder: false,
      fullUrl: raw
    };
  }
  try {
    const parsed = new URL(raw);
    const host = parsed.hostname.replace(/^www\./, "") || raw;
    return {
      text: host,
      icon: parsed.protocol === "https:" ? "lock" : "globe",
      isPlaceholder: false,
      fullUrl: raw
    };
  } catch {
    return {
      text: raw,
      icon: "globe",
      isPlaceholder: false,
      fullUrl: raw
    };
  }
}

function renderToolbar() {
  const tab = activeTabObj();
  const hasTab = Boolean(tab);
  const display = formatUrlDisplay(tab);
  const isCompact = Boolean(state.compact);
  const hasSplit = Boolean(state.split);

  if (hasTab !== lastToolbarHasTab) {
    lastToolbarHasTab = hasTab;
    el.btnBack.disabled = !hasTab;
    el.btnForward.disabled = !hasTab;
    el.btnReload.disabled = !hasTab;
  }
  if (display.text !== lastToolbarUrlText) {
    lastToolbarUrlText = display.text;
    el.urlBarText.textContent = display.text;
  }
  if (display.icon !== lastToolbarUrlIcon) {
    lastToolbarUrlIcon = display.icon;
    el.urlBarIcon.textContent = "";
    el.urlBarIcon.appendChild(createIcon(display.icon));
  }
  if (display.isPlaceholder !== lastToolbarPlaceholder) {
    lastToolbarPlaceholder = display.isPlaceholder;
    el.urlBarBtn.classList.toggle("is-placeholder", display.isPlaceholder);
  }
  const urlTitle = display.fullUrl || `Search or enter URL (${keyLabel("Ctrl+L")})`;
  if (urlTitle !== lastToolbarUrlTitle) {
    lastToolbarUrlTitle = urlTitle;
    el.urlBarBtn.title = urlTitle;
  }
  const bookmarked = hasTab && (state.bookmarks || []).some((b) => b.url === tab.url);
  el.btnBookmark.disabled = !hasTab;
  el.btnBookmark.classList.toggle("active", bookmarked);
  el.btnBookmark.setAttribute("aria-pressed", String(bookmarked));
  el.btnBookmark.title = `${bookmarked ? "Remove bookmark" : "Bookmark this page"} (${keyLabel("Ctrl+D")})`;
  if (isCompact !== lastToolbarCompact) {
    lastToolbarCompact = isCompact;
    el.btnCompact.classList.toggle("active", isCompact);
    el.btnCompact.setAttribute("aria-pressed", String(isCompact));
  }
  if (hasSplit !== lastToolbarSplit) {
    lastToolbarSplit = hasSplit;
    el.btnSplit.classList.toggle("active", hasSplit);
  }
}

function startSplitDrag(ev, layout, index, ratios, containerEl) {
  ev.preventDefault();
  ev.currentTarget?.setPointerCapture?.(ev.pointerId);
  const rect = containerEl.getBoundingClientRect();
  const startPos = layout === "row" ? ev.clientX : ev.clientY;
  const totalSize = layout === "row" ? rect.width : rect.height;
  if (totalSize <= 0) return;

  const base = ratios.slice();
  const pairSum = base[index] + base[index + 1];
  const minRatio = 0.14;

  const onMove = (moveEv) => {
    const delta = (layout === "row" ? moveEv.clientX : moveEv.clientY) - startPos;
    const deltaRatio = delta / totalSize;
    const nextA = Math.min(Math.max(minRatio, base[index] + deltaRatio), pairSum - minRatio);
    const nextB = pairSum - nextA;
    const nextRatios = base.slice();
    nextRatios[index] = Number(nextA.toFixed(4));
    nextRatios[index + 1] = Number(nextB.toFixed(4));

    if (splitRaf) cancelAnimationFrame(splitRaf);
    splitRaf = requestAnimationFrame(() => {
      splitRaf = 0;
      send({ cmd: "split.resize", ratios: nextRatios });
    });
  };

  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function startGridDrag(ev, axis, colRatio, rowRatio, count, containerEl) {
  ev.preventDefault();
  ev.currentTarget?.setPointerCapture?.(ev.pointerId);
  const rect = containerEl.getBoundingClientRect();
  const minRatio = 0.18;

  const onMove = (moveEv) => {
    let nextCol = colRatio;
    let nextRow = rowRatio;
    if (axis === "col" && rect.width > 0) {
      nextCol = Math.min(Math.max(minRatio, (moveEv.clientX - rect.left) / rect.width), 1 - minRatio);
    } else if (axis === "row" && rect.height > 0) {
      nextRow = Math.min(Math.max(minRatio, (moveEv.clientY - rect.top) / rect.height), 1 - minRatio);
    }
    let nextRatios;
    if (count <= 2) {
      nextRatios = [Number(nextCol.toFixed(4)), Number((1 - nextCol).toFixed(4))];
    } else if (count === 3) {
      const r0 = Number((nextCol * nextRow).toFixed(4));
      const r1 = Number(((1 - nextCol) * nextRow).toFixed(4));
      nextRatios = [r0, r1, Number((1 - r0 - r1).toFixed(4))];
    } else {
      const r0 = Number((nextCol * nextRow).toFixed(4));
      const r1 = Number(((1 - nextCol) * nextRow).toFixed(4));
      const r2 = Number((nextCol * (1 - nextRow)).toFixed(4));
      nextRatios = [r0, r1, r2, Number((1 - r0 - r1 - r2).toFixed(4))];
    }

    if (splitRaf) cancelAnimationFrame(splitRaf);
    splitRaf = requestAnimationFrame(() => {
      splitRaf = 0;
      send({ cmd: "split.resize", ratios: nextRatios });
    });
  };

  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  };

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function renderSplit(splitKey) {
  const split = state.split;
  const activeWs = state.activeWorkspace;
  const validSplitIds = split && Array.isArray(split.tabIds)
    ? split.tabIds.filter((id) => {
      const t = tabById.get(id);
      return t && t.workspace === activeWs;
    })
    : [];
  let renderKey = "null";
  if (validSplitIds.length >= 2) {
    let meta = "";
    for (const id of validSplitIds) {
      const t = tabById.get(id);
      meta += `|${id}:${state.activeTab === id ? 1 : 0}:${t?.title || ""}:${t?.url || ""}:${t?.favicon || ""}`;
    }
    renderKey = splitKey + meta;
  }

  if (renderKey === lastSplitRenderKey) return;
  lastSplitRenderKey = renderKey;

  el.splitLayer.textContent = "";
  el.splitLayer.className = "split-layer";
  if (renderKey === "null") {
    el.splitLayer.hidden = true;
    return;
  }

  el.splitLayer.hidden = false;
  const layout = split.layout || "row";
  el.splitLayer.classList.add(`layout-${layout}`);

  const ids = validSplitIds;
  const n = ids.length;
  const rawRatios = Array.isArray(split.ratios) && split.ratios.length >= 2
    ? split.ratios
    : ids.map(() => 1 / n);

  const closePaneIdx = layout === "column" ? 0 : layout === "grid" ? 1 : n - 1;

  const makeCloseSplitBtn = () => {
    const closeSplitBtn = document.createElement("button");
    closeSplitBtn.type = "button";
    closeSplitBtn.className = "split-close-btn";
    closeSplitBtn.setAttribute("aria-label", "Close split view");
    closeSplitBtn.appendChild(createIcon("close"));
    const lbl = document.createElement("span");
    lbl.textContent = "Unsplit";
    closeSplitBtn.appendChild(lbl);
    closeSplitBtn.addEventListener("click", () => send({ cmd: "split.close" }));
    return closeSplitBtn;
  };

  const makePane = (tabId, withCloseBtn) => {
    const tab = tabById.get(tabId);
    const pane = document.createElement("div");
    pane.className = "split-pane";
    pane.dataset.tabId = tabId;
    if (state.activeTab === tabId) pane.classList.add("active");

    const header = document.createElement("div");
    header.className = "split-pane-header";

    const bar = document.createElement("div");
    bar.className = "split-pane-bar";
    if (tab) {
      bar.appendChild(createFavicon(tab.favicon, tab.title, tab.url));
    }
    const titleBtn = document.createElement("button");
    titleBtn.type = "button";
    titleBtn.className = "split-pane-title";
    titleBtn.textContent = (tab ? tab.title || tab.url : tabId) || "Tab";
    titleBtn.addEventListener("click", () => send({ cmd: "tab.activate", id: tabId }));
    bar.appendChild(titleBtn);
    header.appendChild(bar);
    if (withCloseBtn) {
      header.appendChild(makeCloseSplitBtn());
    }

    const body = document.createElement("div");
    body.className = "split-pane-body";
    body.addEventListener("pointerdown", () => {
      if (state.activeTab !== tabId) send({ cmd: "tab.activate", id: tabId });
    });

    pane.appendChild(header);
    pane.appendChild(body);
    return pane;
  };

  if (layout === "grid") {
    let colRatio = 0.5;
    let rowRatio = 0.5;
    if (n <= 2) {
      const s = (rawRatios[0] || 0.5) + (rawRatios[1] || 0.5);
      colRatio = s > 0 ? (rawRatios[0] || 0.5) / s : 0.5;
    } else if (n === 3) {
      const r0 = rawRatios[0] ?? 1 / 3;
      const r1 = rawRatios[1] ?? 1 / 3;
      const r2 = rawRatios[2] ?? 1 / 3;
      const total = r0 + r1 + r2 || 1;
      const topSum = r0 + r1;
      rowRatio = topSum / total;
      colRatio = topSum > 0 ? r0 / topSum : 0.5;
    } else {
      const r0 = rawRatios[0] ?? 0.25;
      const r1 = rawRatios[1] ?? 0.25;
      const r2 = rawRatios[2] ?? 0.25;
      const r3 = rawRatios[3] ?? 0.25;
      const total = r0 + r1 + r2 + r3 || 1;
      colRatio = (r0 + r2) / total;
      rowRatio = (r0 + r1) / total;
    }
    colRatio = Math.min(Math.max(0.18, colRatio), 0.82);
    rowRatio = Math.min(Math.max(0.18, rowRatio), 0.82);
    el.splitLayer.style.gridTemplateColumns = `${colRatio}fr ${1 - colRatio}fr`;
    el.splitLayer.style.gridTemplateRows = n > 2 ? `${rowRatio}fr ${1 - rowRatio}fr` : "1fr";

    ids.forEach((tabId, i) => {
      const pane = makePane(tabId, i === closePaneIdx);
      if (n === 3 && i === 2) {
        pane.style.gridColumn = "1 / -1";
      }
      el.splitLayer.appendChild(pane);
    });

    const vDiv = document.createElement("div");
    vDiv.className = "split-grid-divider vertical";
    vDiv.style.left = `calc(${colRatio * 100}% + ${0.5 - colRatio} * var(--divider-size))`;
    if (n === 3) {
      vDiv.style.bottom = `calc(${(1 - rowRatio) * 100}% + ${rowRatio - 0.5} * var(--divider-size))`;
    }
    vDiv.setAttribute("role", "separator");
    vDiv.setAttribute("aria-orientation", "vertical");
    vDiv.addEventListener("pointerdown", (ev) => startGridDrag(ev, "col", colRatio, rowRatio, n, el.splitLayer));
    el.splitLayer.appendChild(vDiv);

    if (n > 2) {
      const hDiv = document.createElement("div");
      hDiv.className = "split-grid-divider horizontal";
      hDiv.style.top = `calc(${rowRatio * 100}% + ${0.5 - rowRatio} * var(--divider-size))`;
      hDiv.setAttribute("role", "separator");
      hDiv.setAttribute("aria-orientation", "horizontal");
      hDiv.addEventListener("pointerdown", (ev) => startGridDrag(ev, "row", colRatio, rowRatio, n, el.splitLayer));
      el.splitLayer.appendChild(hDiv);
    }
  } else {
    el.splitLayer.style.gridTemplateColumns = "";
    el.splitLayer.style.gridTemplateRows = "";
    const sum = rawRatios.slice(0, n).reduce((a, b) => a + b, 0) || 1;
    const norm = ids.map((_, i) => (rawRatios[i] ?? 1 / n) / sum);

    ids.forEach((tabId, i) => {
      const pane = makePane(tabId, i === closePaneIdx);
      pane.style.flex = `${norm[i]} 1 0%`;
      el.splitLayer.appendChild(pane);

      if (i < n - 1) {
        const divider = document.createElement("div");
        divider.className = layout === "row" ? "split-divider vertical" : "split-divider horizontal";
        divider.setAttribute("role", "separator");
        divider.setAttribute("aria-orientation", layout === "row" ? "vertical" : "horizontal");
        divider.addEventListener("pointerdown", (ev) => startSplitDrag(ev, layout, i, norm, el.splitLayer));
        el.splitLayer.appendChild(divider);
      }
    });
  }
}

function renderGlance() {
  const glanceKey = state.glance ? `${state.glance.url || ""}\0${state.glance.title || ""}` : "null";
  if (glanceKey === lastGlanceKey) return;
  const wasOpen = lastGlanceKey !== "" && lastGlanceKey !== "null";
  lastGlanceKey = glanceKey;

  el.glanceLayer.textContent = "";
  if (!state.glance) {
    el.glanceLayer.hidden = true;
    if (wasOpen && glanceReturnFocusEl && glanceReturnFocusEl.isConnected && !isOverlayOpen()) {
      glanceReturnFocusEl.focus();
    }
    glanceReturnFocusEl = null;
    return;
  }
  if (!wasOpen) {
    const activeEl = document.activeElement;
    if (activeEl && activeEl !== document.body && !el.glanceLayer.contains(activeEl)) {
      glanceReturnFocusEl = activeEl;
    } else {
      glanceReturnFocusEl = null;
    }
  }
  el.glanceLayer.hidden = false;

  const frame = document.createElement("div");
  frame.className = "glance-frame";
  frame.setAttribute("role", "dialog");
  frame.setAttribute("aria-modal", "true");
  frame.setAttribute("aria-label", state.glance.title || "Glance preview");
  frame.tabIndex = -1;

  const header = document.createElement("div");
  header.className = "glance-header";

  const meta = document.createElement("div");
  meta.className = "glance-meta";
  const title = document.createElement("span");
  title.className = "glance-title";
  title.textContent = state.glance.title || "Preview";
  const url = document.createElement("span");
  url.className = "glance-url";
  url.textContent = state.glance.url || "";
  meta.appendChild(title);
  meta.appendChild(url);

  const actions = document.createElement("div");
  actions.className = "glance-actions";

  const expandBtn = document.createElement("button");
  expandBtn.type = "button";
  expandBtn.className = "icon-btn";
  expandBtn.setAttribute("aria-label", "Expand glance to full tab");
  expandBtn.title = "Expand to tab";
  expandBtn.appendChild(createIcon("expand"));
  expandBtn.addEventListener("click", () => send({ cmd: "glance.expand" }));

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "icon-btn";
  closeBtn.setAttribute("aria-label", "Close glance");
  closeBtn.title = "Close (Esc)";
  closeBtn.appendChild(createIcon("close"));
  closeBtn.addEventListener("click", () => send({ cmd: "glance.close" }));

  actions.appendChild(expandBtn);
  actions.appendChild(closeBtn);
  header.appendChild(meta);
  header.appendChild(actions);

  const body = document.createElement("div");
  body.className = "glance-body";

  frame.appendChild(header);
  frame.appendChild(body);
  frame.addEventListener("keydown", (ev) => {
    if (ev.key === "Tab") {
      const focusables = [expandBtn, closeBtn];
      const idx = focusables.indexOf(document.activeElement);
      ev.preventDefault();
      if (ev.shiftKey) {
        focusables[idx <= 0 ? focusables.length - 1 : idx - 1].focus();
      } else {
        focusables[idx < 0 || idx >= focusables.length - 1 ? 0 : idx + 1].focus();
      }
    }
  });
  el.glanceLayer.appendChild(frame);
  if (!isOverlayOpen()) {
    closeBtn.focus();
  }
}

function render() {
  if (!state) return;

  tabById = new Map();
  for (const t of state.tabs || []) {
    tabById.set(t.id, t);
  }

  const ws = activeWorkspaceObj();
  applyTheme(ws);
  syncBatterySaverClass();

  const wasCompact = document.body.classList.contains("compact");
  const isCompact = Boolean(state.compact);
  if (wasCompact !== isCompact) {
    document.body.classList.toggle("compact", isCompact);
    if (isCompact) {
      if (el.sidebar.contains(document.activeElement)) {
        document.activeElement.blur();
      }
    } else {
      document.body.classList.remove("sidebar-peek");
      el.sidebar.style.willChange = "";
    }
  }

  const splitKey = JSON.stringify(state.split || null);
  const splitChanged = splitKey !== lastSplitKey;
  lastSplitKey = splitKey;

  renderWorkspaceHeader(ws);
  renderEssentials();
  renderTabs();
  renderWorkspaceDots();
  renderToolbar();
  renderSplit(splitKey);
  renderGlance();
  syncPanelsState(state);

  if (wasCompact !== isCompact || splitChanged) {
    reportLayout(true);
  } else {
    reportLayout(false);
  }
}

function wireSidebarDelegation() {
  el.essentials.addEventListener("click", (ev) => {
    const tile = ev.target.closest(".essential-tile[data-essential-id]");
    if (!tile || !state) return;
    setRovingEssEl(tile);
    const ess = (state.essentials || []).find((e) => e.id === tile.dataset.essentialId);
    if (!ess) return;
    send({ cmd: "essential.open", id: ess.id });
  });

  el.essentials.addEventListener("contextmenu", (ev) => {
    const tile = ev.target.closest(".essential-tile[data-essential-id]");
    if (!tile || !state) return;
    const ess = (state.essentials || []).find((e) => e.id === tile.dataset.essentialId);
    if (!ess) return;
    ev.preventDefault();
    openEssentialContextMenu(ess, ev.clientX, ev.clientY, tile);
  });

  el.essentials.addEventListener("focusin", (ev) => {
    const tile = ev.target.closest(".essential-tile[data-essential-id]");
    if (tile) setRovingEssEl(tile);
  });

  el.essentials.addEventListener("keydown", (ev) => {
    const tile = ev.target.closest(".essential-tile[data-essential-id]");
    if (!tile) return;
    const tiles = lastEssentialEls;
    const idx = tiles.indexOf(tile);
    if (idx < 0) return;

    if (ev.key === "ArrowRight") {
      ev.preventDefault();
      const next = tiles[Math.min(idx + 1, tiles.length - 1)];
      if (next) {
        setRovingEssEl(next);
        next.focus();
      }
    } else if (ev.key === "ArrowLeft") {
      ev.preventDefault();
      const prev = tiles[Math.max(idx - 1, 0)];
      if (prev) {
        setRovingEssEl(prev);
        prev.focus();
      }
    } else if (ev.key === "ArrowDown") {
      ev.preventDefault();
      const cols = Math.max(1, getComputedStyle(el.essentials).gridTemplateColumns.split(/\s+/).filter(Boolean).length);
      const down = tiles[Math.min(idx + cols, tiles.length - 1)];
      if (down) {
        setRovingEssEl(down);
        down.focus();
      }
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      const cols = Math.max(1, getComputedStyle(el.essentials).gridTemplateColumns.split(/\s+/).filter(Boolean).length);
      const up = tiles[Math.max(idx - cols, 0)];
      if (up) {
        setRovingEssEl(up);
        up.focus();
      }
    } else if (ev.key === "Home") {
      ev.preventDefault();
      if (tiles[0]) {
        setRovingEssEl(tiles[0]);
        tiles[0].focus();
      }
    } else if (ev.key === "End") {
      ev.preventDefault();
      const last = tiles[tiles.length - 1];
      if (last) {
        setRovingEssEl(last);
        last.focus();
      }
    } else if (ev.key === "ContextMenu" || (ev.shiftKey && ev.key === "F10")) {
      const ess = (state?.essentials || []).find((e) => e.id === tile.dataset.essentialId);
      if (!ess) return;
      ev.preventDefault();
      const rect = tile.getBoundingClientRect();
      openEssentialContextMenu(ess, rect.left + 8, rect.bottom + 4, tile);
    }
  });

  el.tabsScroll.addEventListener("click", (ev) => {
    if (!state) return;
    const addBtn = ev.target.closest(".section-add-btn");
    if (addBtn) {
      openPromptDialog({
        title: "New Folder",
        label: "Folder Name",
        placeholder: "Research, Reading, Docs...",
        submitLabel: "Create",
        onSubmit: (name) => send({ cmd: "folder.create", name, workspace: state.activeWorkspace })
      });
      return;
    }

    const audio = ev.target.closest(".tab-audio");
    if (audio) {
      const row = audio.closest(".tab-item[data-tab-id]");
      if (row) {
        ev.stopPropagation();
        send({ cmd: "tab.mute", id: row.dataset.tabId });
      }
      return;
    }

    const closeBtn = ev.target.closest(".tab-close");
    if (closeBtn) {
      const row = closeBtn.closest(".tab-item[data-tab-id]");
      if (row) {
        ev.stopPropagation();
        send({ cmd: "tab.close", id: row.dataset.tabId });
      }
      return;
    }

    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row) {
      setRovingTreeEl(row);
      send({ cmd: "tab.activate", id: row.dataset.tabId });
      return;
    }

    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow) {
      const folder = (state.folders || []).find((f) => f.id === folderRow.dataset.folderId);
      if (folder) {
        setRovingTreeEl(folderRow);
        send({ cmd: "folder.update", id: folder.id, collapsed: !folder.collapsed });
      }
    }
  });

  el.tabsScroll.addEventListener("auxclick", (ev) => {
    if (ev.button !== 1) return;
    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (!row) return;
    ev.preventDefault();
    send({ cmd: "tab.close", id: row.dataset.tabId });
  });

  el.tabsScroll.addEventListener("contextmenu", (ev) => {
    if (!state) return;
    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row) {
      const tab = tabById.get(row.dataset.tabId);
      if (!tab) return;
      ev.preventDefault();
      openTabContextMenu(tab, ev.clientX, ev.clientY, row);
      return;
    }
    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow) {
      const folder = (state.folders || []).find((f) => f.id === folderRow.dataset.folderId);
      if (!folder) return;
      ev.preventDefault();
      openFolderContextMenu(folder, ev.clientX, ev.clientY, folderRow);
    }
  });

  el.tabsScroll.addEventListener("focusin", (ev) => {
    if (ev.target.getAttribute?.("role") === "treeitem") {
      setRovingTreeEl(ev.target);
    }
  });

  el.tabsScroll.addEventListener("keydown", (ev) => {
    if (!state) return;
    const item = ev.target;
    if (item.getAttribute?.("role") !== "treeitem") return;

    const items = lastVisibleTreeItems;
    const idx = items.indexOf(item);
    if (idx < 0) return;

    const tabId = item.dataset.tabId;
    const folderId = item.dataset.folderId;

    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      const next = items[Math.min(idx + 1, items.length - 1)];
      if (next) {
        setRovingTreeEl(next);
        next.focus();
      }
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      const prev = items[Math.max(idx - 1, 0)];
      if (prev) {
        setRovingTreeEl(prev);
        prev.focus();
      }
    } else if (ev.key === "Home") {
      ev.preventDefault();
      if (items[0]) {
        setRovingTreeEl(items[0]);
        items[0].focus();
      }
    } else if (ev.key === "End") {
      ev.preventDefault();
      const last = items[items.length - 1];
      if (last) {
        setRovingTreeEl(last);
        last.focus();
      }
    } else if (ev.key === "Enter" || ev.key === " ") {
      ev.preventDefault();
      if (tabId) {
        send({ cmd: "tab.activate", id: tabId });
      } else if (folderId) {
        const folder = (state.folders || []).find((f) => f.id === folderId);
        if (folder) {
          send({ cmd: "folder.update", id: folder.id, collapsed: !folder.collapsed });
        }
      }
    } else if (ev.key === "ArrowRight") {
      if (folderId) {
        ev.preventDefault();
        const folder = (state.folders || []).find((f) => f.id === folderId);
        if (!folder) return;
        if (folder.collapsed) {
          send({ cmd: "folder.update", id: folder.id, collapsed: false });
        } else {
          const block = item.closest(".folder-block");
          const firstChild = block?.querySelector('.folder-children [role="treeitem"]');
          if (firstChild) {
            setRovingTreeEl(firstChild);
            firstChild.focus();
          }
        }
      }
    } else if (ev.key === "ArrowLeft") {
      if (folderId) {
        ev.preventDefault();
        const folder = (state.folders || []).find((f) => f.id === folderId);
        if (!folder) return;
        if (!folder.collapsed) {
          send({ cmd: "folder.update", id: folder.id, collapsed: true });
        } else {
          const parentBlock = item.closest(".folder-block")?.parentElement?.closest(".folder-block");
          const parentRow = parentBlock?.querySelector(":scope > .folder-row");
          if (parentRow) {
            setRovingTreeEl(parentRow);
            parentRow.focus();
          }
        }
      } else if (tabId) {
        const parentBlock = item.closest(".folder-block");
        const parentRow = parentBlock?.querySelector(":scope > .folder-row");
        if (parentRow) {
          ev.preventDefault();
          setRovingTreeEl(parentRow);
          parentRow.focus();
        }
      }
    } else if (ev.key === "Delete") {
      if (tabId) {
        ev.preventDefault();
        send({ cmd: "tab.close", id: tabId });
      }
    } else if (ev.key === "ContextMenu" || (ev.shiftKey && ev.key === "F10")) {
      ev.preventDefault();
      const rect = item.getBoundingClientRect();
      if (tabId) {
        const tab = tabById.get(tabId);
        if (tab) openTabContextMenu(tab, rect.left + 12, rect.bottom + 2, item);
      } else if (folderId) {
        const folder = (state.folders || []).find((f) => f.id === folderId);
        if (folder) openFolderContextMenu(folder, rect.left + 12, rect.bottom + 2, item);
      }
    }
  });

  const clearDragIndicators = () => {
    el.tabsScroll.querySelectorAll(".drop-before, .drop-after, .drag-over").forEach((n) => {
      n.classList.remove("drop-before", "drop-after", "drag-over");
    });
  };

  const canNestFolder = (childId, targetParentId) => {
    if (!state || !childId || !targetParentId || childId === targetParentId) return false;
    const child = (state.folders || []).find((f) => f.id === childId);
    const target = (state.folders || []).find((f) => f.id === targetParentId);
    if (!child || !target) return false;
    if (child.workspace !== target.workspace) return false;
    if (target.parent) return false;
    if (child.parent === target.id) return false;
    const hasChildren = (state.folders || []).some((f) => f.parent === child.id);
    return !hasChildren;
  };

  el.tabsScroll.addEventListener("dragstart", (ev) => {
    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row) {
      dragTabId = row.dataset.tabId;
      dragFolderId = null;
      row.classList.add("dragging");
      ev.dataTransfer.effectAllowed = "move";
      ev.dataTransfer.setData("text/plain", dragTabId);
      return;
    }
    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow) {
      dragFolderId = folderRow.dataset.folderId;
      dragTabId = null;
      folderRow.classList.add("dragging");
      ev.dataTransfer.effectAllowed = "move";
      ev.dataTransfer.setData("text/plain", `folder:${dragFolderId}`);
    }
  });

  el.tabsScroll.addEventListener("dragend", (ev) => {
    const row = ev.target.closest(".tab-item[data-tab-id]");
    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    dragTabId = null;
    dragFolderId = null;
    if (row) row.classList.remove("dragging");
    if (folderRow) folderRow.classList.remove("dragging");
    clearDragIndicators();
  });

  el.tabsScroll.addEventListener("dragover", (ev) => {
    if (dragFolderId) {
      const folderRow = ev.target.closest(".folder-row[data-folder-id]");
      if (folderRow && canNestFolder(dragFolderId, folderRow.dataset.folderId)) {
        ev.preventDefault();
        folderRow.classList.add("drag-over");
        return;
      }
      const dropzone = ev.target.closest(".regular-dropzone");
      if (dropzone) {
        const dragged = (state?.folders || []).find((f) => f.id === dragFolderId);
        if (dragged?.parent) {
          ev.preventDefault();
          dropzone.classList.add("drag-over");
        }
      }
      return;
    }
    if (!dragTabId) return;
    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row) {
      if (row.dataset.tabId === dragTabId) return;
      ev.preventDefault();
      const rect = row.getBoundingClientRect();
      const before = ev.clientY < rect.top + rect.height / 2;
      row.classList.toggle("drop-before", before);
      row.classList.toggle("drop-after", !before);
      return;
    }
    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow) {
      ev.preventDefault();
      folderRow.classList.add("drag-over");
      return;
    }
    const dropzone = ev.target.closest(".regular-dropzone");
    if (dropzone) {
      ev.preventDefault();
      dropzone.classList.add("drag-over");
    }
  });

  el.tabsScroll.addEventListener("dragleave", (ev) => {
    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row && !row.contains(ev.relatedTarget)) {
      row.classList.remove("drop-before", "drop-after");
      return;
    }
    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow && !folderRow.contains(ev.relatedTarget)) {
      folderRow.classList.remove("drag-over");
      return;
    }
    const dropzone = ev.target.closest(".regular-dropzone");
    if (dropzone && !dropzone.contains(ev.relatedTarget)) {
      dropzone.classList.remove("drag-over");
    }
  });

  el.tabsScroll.addEventListener("drop", (ev) => {
    if (!state) return;
    const rawTransfer = ev.dataTransfer ? ev.dataTransfer.getData("text/plain") : "";
    const fromFolderId = dragFolderId || (rawTransfer.startsWith("folder:") ? rawTransfer.slice(7) : null);
    if (fromFolderId) {
      const folderRow = ev.target.closest(".folder-row[data-folder-id]");
      if (folderRow) {
        ev.preventDefault();
        folderRow.classList.remove("drag-over");
        const targetId = folderRow.dataset.folderId;
        if (canNestFolder(fromFolderId, targetId)) {
          send({ cmd: "folder.update", id: fromFolderId, parent: targetId });
          const targetFolder = (state.folders || []).find((f) => f.id === targetId);
          if (targetFolder?.collapsed) {
            send({ cmd: "folder.update", id: targetId, collapsed: false });
          }
        }
        return;
      }
      const dropzone = ev.target.closest(".regular-dropzone");
      if (dropzone) {
        ev.preventDefault();
        dropzone.classList.remove("drag-over");
        const dragged = (state.folders || []).find((f) => f.id === fromFolderId);
        if (dragged?.parent) {
          send({ cmd: "folder.update", id: fromFolderId, parent: null });
        }
      }
      return;
    }

    const fromId = dragTabId || rawTransfer;
    const fromTab = fromId ? tabById.get(fromId) : null;
    const wsTabs = workspaceTabs(state.activeWorkspace);

    const row = ev.target.closest(".tab-item[data-tab-id]");
    if (row) {
      ev.preventDefault();
      const rect = row.getBoundingClientRect();
      const before = ev.clientY < rect.top + rect.height / 2;
      row.classList.remove("drop-before", "drop-after");
      const targetTab = tabById.get(row.dataset.tabId);
      if (!fromId || !targetTab || fromId === targetTab.id) return;
      const remaining = wsTabs.filter((t) => t.id !== fromId);
      const targetIdx = remaining.findIndex((t) => t.id === targetTab.id);
      if (targetIdx < 0) return;
      const nextIdx = before ? targetIdx : targetIdx + 1;
      if (fromTab && Boolean(fromTab.pinned) !== Boolean(targetTab.pinned)) {
        send({ cmd: "tab.pin", id: fromId, pinned: Boolean(targetTab.pinned) });
      }
      send({
        cmd: "tab.move",
        id: fromId,
        index: nextIdx,
        folder: targetTab.pinned ? null : (targetTab.folder || null)
      });
      return;
    }

    const folderRow = ev.target.closest(".folder-row[data-folder-id]");
    if (folderRow) {
      ev.preventDefault();
      folderRow.classList.remove("drag-over");
      if (!fromId) return;
      if (fromTab?.pinned) {
        send({ cmd: "tab.pin", id: fromId, pinned: false });
      }
      const remaining = wsTabs.filter((t) => t.id !== fromId);
      send({ cmd: "tab.move", id: fromId, index: remaining.length, folder: folderRow.dataset.folderId });
      return;
    }

    const dropzone = ev.target.closest(".regular-dropzone");
    if (dropzone) {
      ev.preventDefault();
      dropzone.classList.remove("drag-over");
      if (!fromId) return;
      if (fromTab?.pinned) {
        send({ cmd: "tab.pin", id: fromId, pinned: false });
      }
      const remaining = wsTabs.filter((t) => t.id !== fromId);
      send({ cmd: "tab.move", id: fromId, index: remaining.length, folder: null });
    }
  });

  el.wsDots.addEventListener("click", (ev) => {
    const dot = ev.target.closest(".ws-dot[data-ws-id]");
    if (!dot) return;
    setRovingDotEl(dot);
    send({ cmd: "workspace.switch", id: dot.dataset.wsId });
  });

  el.wsDots.addEventListener("focusin", (ev) => {
    const dot = ev.target.closest(".ws-dot[data-ws-id]");
    if (dot) setRovingDotEl(dot);
  });

  el.wsDots.addEventListener("keydown", (ev) => {
    const dot = ev.target.closest(".ws-dot[data-ws-id]");
    if (!dot) return;
    const dots = lastWsDotEls;
    const idx = dots.indexOf(dot);
    if (idx < 0) return;

    if (ev.key === "ArrowRight" || ev.key === "ArrowDown") {
      ev.preventDefault();
      const next = dots[(idx + 1) % dots.length];
      if (next) {
        setRovingDotEl(next);
        next.focus();
      }
    } else if (ev.key === "ArrowLeft" || ev.key === "ArrowUp") {
      ev.preventDefault();
      const prev = dots[(idx - 1 + dots.length) % dots.length];
      if (prev) {
        setRovingDotEl(prev);
        prev.focus();
      }
    } else if (ev.key === "Home") {
      ev.preventDefault();
      if (dots[0]) {
        setRovingDotEl(dots[0]);
        dots[0].focus();
      }
    } else if (ev.key === "End") {
      ev.preventDefault();
      const last = dots[dots.length - 1];
      if (last) {
        setRovingDotEl(last);
        last.focus();
      }
    } else if (ev.key === "Enter" || ev.key === " ") {
      ev.preventDefault();
      send({ cmd: "workspace.switch", id: dot.dataset.wsId });
    }
  });
}

function wireEvents() {
  wireSidebarDelegation();

  el.wsHeaderBtn.addEventListener("click", () => {
    const ws = activeWorkspaceObj();
    if (!ws) return;
    const rect = el.wsHeaderBtn.getBoundingClientRect();
    openMenu(
      [
        {
          label: "Edit Workspace & Theme",
          icon: "edit",
          action: () => openWorkspaceDialog("edit", ws)
        },
        {
          label: "New Workspace",
          icon: "plus",
          action: () => openWorkspaceDialog("create")
        },
        { separator: true },
        {
          label: "Agent Control",
          icon: "bot",
          checked: Boolean(state.agentEnabled),
          action: () => send({ cmd: "agent.toggle", enabled: !state.agentEnabled })
        },
        { separator: true },
        {
          label: "Delete Workspace",
          icon: "trash",
          danger: true,
          disabled: state.workspaces.length <= 1,
          action: () => send({ cmd: "workspace.delete", id: ws.id })
        }
      ],
      rect.left,
      rect.bottom + 6,
      el.wsHeaderBtn
    );
  });

  el.btnNewFolder.addEventListener("click", () => {
    if (!state) return;
    openPromptDialog({
      title: "New Folder",
      label: "Folder Name",
      placeholder: "Research, Reading, Docs...",
      submitLabel: "Create",
      onSubmit: (name) => send({ cmd: "folder.create", name, workspace: state.activeWorkspace })
    });
  });

  el.newTabBtn.addEventListener("click", () => {
    if (!state) return;
    send({ cmd: "tab.new", workspace: state.activeWorkspace });
  });

  el.btnSettings.addEventListener("click", () => openSettings(state));
  el.btnMods.addEventListener("click", () => openMods(modsList));
  el.btnBookmarks.addEventListener("click", () => {
    const rect = el.btnBookmarks.getBoundingClientRect();
    openMenu(
      [
        { label: "Bookmarks", icon: "book", action: () => openBookmarks() },
        { label: "History", icon: "history", shortcut: IS_MAC ? "Ctrl+Y" : "Ctrl+H", action: () => openHistory() },
        { label: "Downloads", icon: "download", shortcut: IS_MAC ? "Ctrl+Alt+L" : "Ctrl+J", action: () => openDownloads() }
      ],
      rect.left,
      rect.top - 112,
      el.btnBookmarks
    );
  });
  el.btnBookmark.addEventListener("click", () => {
    if (state?.activeTab) send({ cmd: "bookmark.toggle", tabId: state.activeTab });
  });
  el.btnTaskmgr.addEventListener("click", () => {
    send({ cmd: "tab.new", url: "inertial://taskmanager" });
  });

  el.btnBack.addEventListener("click", () => {
    if (state?.activeTab) send({ cmd: "nav.back", id: state.activeTab });
  });
  el.btnForward.addEventListener("click", () => {
    if (state?.activeTab) send({ cmd: "nav.forward", id: state.activeTab });
  });
  el.btnReload.addEventListener("click", () => {
    if (state?.activeTab) send({ cmd: "nav.reload", id: state.activeTab });
  });

  el.urlBarBtn.addEventListener("click", () => {
    const tab = activeTabObj();
    const initial = tab?.url && tab.url !== "https://start.inertial.local" ? tab.url : "";
    openPalette(state, initial, { mode: "navigate" });
  });

  el.btnCompact.title = `Compact mode (${keyLabel("Ctrl+Alt+C")})`;
  el.btnCompact.addEventListener("click", () => {
    send({ cmd: "compact.toggle" });
  });

  el.btnSplit.addEventListener("click", () => {
    if (!state) return;
    const rect = el.btnSplit.getBoundingClientRect();
    const canSplit = workspaceTabs(state.activeWorkspace).length >= 2 || Boolean(state.split);
    const items = [
      {
        label: "Side by Side (Row)",
        icon: "splitRow",
        checked: state.split?.layout === "row",
        disabled: !canSplit,
        action: () => openSplitWithLayout("row")
      },
      {
        label: "Stacked (Column)",
        icon: "splitCol",
        checked: state.split?.layout === "column",
        disabled: !canSplit,
        action: () => openSplitWithLayout("column")
      },
      {
        label: "Grid (2-4 Tabs)",
        icon: "splitGrid",
        checked: state.split?.layout === "grid",
        disabled: !canSplit,
        action: () => openSplitWithLayout("grid")
      }
    ];
    if (state.split) {
      items.push(
        { separator: true },
        {
          label: "Close Split View",
          icon: "close",
          danger: true,
          action: () => send({ cmd: "split.close" })
        }
      );
    }
    openMenu(items, rect.left, rect.bottom + 6, el.btnSplit);
  });

  el.glanceLayer.addEventListener("pointerdown", (ev) => {
    if (ev.target === el.glanceLayer) {
      send({ cmd: "glance.close" });
    }
  });

  const clearSidebarWillChange = (ev) => {
    if (ev.target === el.sidebar) {
      el.sidebar.style.willChange = "";
    }
  };
  el.sidebar.addEventListener("transitionend", clearSidebarWillChange);
  el.sidebar.addEventListener("transitioncancel", clearSidebarWillChange);

  const showPeek = () => {
    if (!state?.compact) return;
    if (peekHideTimer) {
      clearTimeout(peekHideTimer);
      peekHideTimer = 0;
    }
    if (!document.body.classList.contains("sidebar-peek")) {
      if (!document.body.classList.contains("battery-saver") && !reducedMotionQuery.matches) {
        el.sidebar.style.willChange = "transform, opacity";
      }
      document.body.classList.add("sidebar-peek");
      flushLayout(false);
    }
  };

  const scheduleHidePeek = () => {
    if (!state?.compact) return;
    if (peekHideTimer) clearTimeout(peekHideTimer);
    peekHideTimer = setTimeout(() => {
      const menuRoot = document.getElementById("menu-root");
      if (menuRoot && !menuRoot.hidden) {
        peekHideTimer = 0;
        return;
      }
      if (el.hotzone.matches(":hover") || el.sidebar.matches(":hover")) {
        peekHideTimer = 0;
        return;
      }
      if (el.sidebar.querySelector(":focus-visible")) {
        peekHideTimer = 0;
        return;
      }
      if (document.body.classList.contains("sidebar-peek")) {
        if (!document.body.classList.contains("battery-saver") && !reducedMotionQuery.matches) {
          el.sidebar.style.willChange = "transform, opacity";
        }
        document.body.classList.remove("sidebar-peek");
        flushLayout(false);
      }
      peekHideTimer = 0;
    }, 180);
  };

  el.hotzone.addEventListener("pointerenter", showPeek);
  el.hotzone.addEventListener("pointerleave", scheduleHidePeek);
  el.sidebar.addEventListener("pointerenter", showPeek);
  el.sidebar.addEventListener("pointerleave", scheduleHidePeek);
  el.sidebar.addEventListener("focusin", showPeek);
  el.sidebar.addEventListener("focusout", (ev) => {
    if (!el.sidebar.contains(ev.relatedTarget)) {
      scheduleHidePeek();
    }
  });
  el.content.addEventListener("pointerdown", () => {
    if (!state?.compact || !document.body.classList.contains("sidebar-peek")) return;
    if (el.sidebar.contains(document.activeElement)) {
      document.activeElement.blur();
    }
    scheduleHidePeek();
  });
  el.content.addEventListener("pointerenter", () => {
    if (!state?.compact || !document.body.classList.contains("sidebar-peek")) return;
    if (!el.sidebar.contains(document.activeElement)) {
      scheduleHidePeek();
    }
  });

  el.sidebarResizer.addEventListener("pointerdown", (ev) => {
    if (state?.compact) return;
    ev.preventDefault();
    ev.currentTarget?.setPointerCapture?.(ev.pointerId);
    const startX = ev.clientX;
    const startW = sidebarWidth;
    const onMove = (moveEv) => {
      sidebarWidth = Math.min(420, Math.max(180, startW + (moveEv.clientX - startX)));
      syncThemeStyle();
      reportLayout(false);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      reportLayout(true);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  });

  const overlayObserver = new MutationObserver(() => flushLayout(false));
  const overlayRootEl = document.getElementById("overlay-root");
  const menuRootEl = document.getElementById("menu-root");
  if (overlayRootEl) overlayObserver.observe(overlayRootEl, { attributes: true, attributeFilter: ["hidden"] });
  if (menuRootEl) overlayObserver.observe(menuRootEl, { attributes: true, attributeFilter: ["hidden"] });

  const resizeObserver = new ResizeObserver(() => reportLayout(false));
  resizeObserver.observe(el.content);
  window.addEventListener("resize", () => reportLayout(false));

  colorSchemeQuery.addEventListener("change", () => {
    const ws = activeWorkspaceObj();
    if (ws?.theme?.mode === "auto") applyTheme(ws);
  });

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      if (ev.shiftKey && !ev.ctrlKey && !ev.altKey) {
        ev.preventDefault();
        send({ cmd: "tab.new", url: "inertial://taskmanager" });
        return;
      }
      if (isOverlayOpen()) {
        ev.preventDefault();
        closeOverlay();
        return;
      }
      if (state?.glance) {
        ev.preventDefault();
        send({ cmd: "glance.close" });
        return;
      }
      const menuRoot = document.getElementById("menu-root");
      if (menuRoot && !menuRoot.hidden) {
        closeMenu(false);
        return;
      }
      if (state?.compact && document.body.classList.contains("sidebar-peek")) {
        if (el.sidebar.contains(document.activeElement)) {
          document.activeElement.blur();
        }
        document.body.classList.remove("sidebar-peek");
      }
      return;
    }

    const primary = IS_MAC ? ev.metaKey : ev.ctrlKey;
    if (!primary && !(ev.ctrlKey && ev.key === "Tab")) return;
    const key = ev.key.toLowerCase();

    if (ev.ctrlKey && !ev.altKey && ev.key === "Tab") {
      const tabs = workspaceTabs(state?.activeWorkspace);
      if (tabs.length) {
        ev.preventDefault();
        const curIdx = Math.max(0, tabs.findIndex((t) => t.id === state.activeTab));
        const delta = ev.shiftKey ? -1 : 1;
        const next = tabs[(curIdx + delta + tabs.length) % tabs.length];
        if (next) send({ cmd: "tab.activate", id: next.id });
      }
      return;
    }

    if (ev.altKey && key === "c") {
      ev.preventDefault();
      send({ cmd: "compact.toggle" });
    } else if (ev.altKey && key === "s") {
      ev.preventDefault();
      openSplitWithLayout("row");
    } else if (!ev.altKey && !ev.shiftKey && key === "l") {
      ev.preventDefault();
      const tab = activeTabObj();
      const initial = tab?.url && tab.url !== "https://start.inertial.local" ? tab.url : "";
      openPalette(state, initial, { mode: "navigate" });
    } else if (!ev.altKey && ev.shiftKey && key === "t") {
      ev.preventDefault();
      send({ cmd: "tab.reopen" });
    } else if (!ev.altKey && !ev.shiftKey && key === "t") {
      ev.preventDefault();
      if (state) openPalette(state, "", { mode: "newtab" });
    } else if (!ev.altKey && !ev.shiftKey && key === "d") {
      ev.preventDefault();
      if (state?.activeTab) send({ cmd: "bookmark.toggle", tabId: state.activeTab });
    } else if (!ev.altKey && !ev.shiftKey && key === "w") {
      const tag = document.activeElement?.tagName;
      const inEditable = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || Boolean(document.activeElement?.isContentEditable);
      if (isOverlayOpen() || inEditable) return;
      ev.preventDefault();
      if (state?.activeTab) send({ cmd: "tab.close", id: state.activeTab });
    } else if (!ev.altKey && !ev.shiftKey && ev.key === "]") {
      ev.preventDefault();
      send({ cmd: "workspace.next" });
    } else if (!ev.altKey && !ev.shiftKey && ev.key === "[") {
      ev.preventDefault();
      send({ cmd: "workspace.prev" });
    } else if (!ev.altKey && !ev.shiftKey && /^[1-9]$/.test(ev.key)) {
      const idx = Number(ev.key) - 1;
      const ws = state?.workspaces?.[idx];
      if (ws) {
        ev.preventDefault();
        send({ cmd: "workspace.switch", id: ws.id });
      }
    }
  });
}

let findTabId = null;

function findEls() {
  return {
    bar: document.getElementById("find-bar"),
    input: document.getElementById("find-input"),
    count: document.getElementById("find-count")
  };
}

function runFind(next, forward = true) {
  const { input, count } = findEls();
  if (findTabId && findTabId !== state?.activeTab) send({ cmd: "tab.find", id: findTabId, text: "" });
  findTabId = state?.activeTab || null;
  if (!findTabId) return;
  if (!input.value) count.textContent = "";
  send({ cmd: "tab.find", id: findTabId, text: input.value, forward, next });
}

function openFind(data) {
  const { bar, input } = findEls();
  if (data?.next && !bar.hidden && input.value) {
    runFind(true, data.forward !== false);
    return;
  }
  bar.hidden = false;
  input.focus();
  input.select();
  if (input.value) runFind(false);
}

function closeFind() {
  const { bar, count } = findEls();
  if (bar.hidden) return;
  bar.hidden = true;
  count.textContent = "";
  if (findTabId) send({ cmd: "tab.find", id: findTabId, text: "" });
  findTabId = null;
}

function initFind() {
  const { input, count } = findEls();
  document.getElementById("find-prev").appendChild(createIcon("chevronDown"));
  document.getElementById("find-next").appendChild(createIcon("chevronDown"));
  document.getElementById("find-close").appendChild(createIcon("close"));
  input.addEventListener("input", () => runFind(false));
  input.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      runFind(true, !ev.shiftKey);
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      closeFind();
    }
  });
  document.getElementById("find-prev").addEventListener("click", () => runFind(true, false));
  document.getElementById("find-next").addEventListener("click", () => runFind(true, true));
  document.getElementById("find-close").addEventListener("click", closeFind);
  if (window.inertial && typeof window.inertial.on === "function") {
    window.inertial.on("find", openFind);
    window.inertial.on("findResult", (result) => {
      if (!result || result.id !== findTabId || !input.value) return;
      count.textContent = result.count ? `${result.active}/${result.count}` : "No matches";
    });
  }
}

function boot() {
  ensureThemeStyleEl();
  renderStaticIcons();
  initTabSections();
  initPanels(send, { splitWithNext: openSplitWithLayout });
  initFind();
  wireEvents();

  if (window.inertial && typeof window.inertial.on === "function") {
    window.inertial.on("state", (nextState) => {
      state = nextState;
      if (findTabId && state.activeTab !== findTabId) closeFind();
      render();
    });
    window.inertial.on("mods", (mods) => {
      applyMods(mods);
    });
    window.inertial.on("downloads", (downloads) => {
      syncPanelsDownloads(downloads);
      el.btnBookmarks.classList.toggle("active", (downloads || []).some((d) => d.state === "progress"));
    });
    window.inertial.on("openPanel", (data) => {
      if (data?.panel === "history") openHistory();
      else if (data?.panel === "downloads") openDownloads();
      else if (data?.panel === "settings" && state) openSettings(state);
    });
    window.inertial.on("power", (power) => {
      lastPower = power || lastPower;
      syncBatterySaverClass();
    });
  }

  reportLayout(true);
}

if (window.__inertialMockReady) {
  window.__inertialMockReady.then(boot);
} else {
  boot();
}
