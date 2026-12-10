import { WORKSPACE_ICONS, createFavicon, createIcon } from "./icons.js";
import { IS_MAC, keyLabel } from "./platform.js";

let currentOverlay = null;
let lastState = null;
let lastMods = [];
let lastDownloads = [];
let sendFn = () => {};
let handlers = {};

export function initPanels(send, panelHandlers) {
  sendFn = send;
  handlers = panelHandlers || {};
}

export function isOverlayOpen() {
  return currentOverlay !== null;
}

export function closeOverlay(restoreFocus = true) {
  const target = currentOverlay?.returnFocusEl || null;
  const root = document.getElementById("overlay-root");
  if (root) {
    root.textContent = "";
    root.hidden = true;
  }
  currentOverlay = null;
  if (restoreFocus && target && target.isConnected && typeof target.focus === "function") {
    target.focus();
  }
}

export function syncPanelsState(state) {
  lastState = state;
  if (currentOverlay?.type === "settings") {
    renderSettingsBody(currentOverlay.body, state);
  } else if (currentOverlay?.type === "bookmarks") {
    renderBookmarksBody(currentOverlay.body, state);
  }
}

export function syncPanelsDownloads(downloads) {
  lastDownloads = Array.isArray(downloads) ? downloads : [];
  if (currentOverlay?.type === "downloads") {
    renderDownloadsBody(currentOverlay.body, lastDownloads);
  }
}

export function syncPanelsMods(mods) {
  lastMods = Array.isArray(mods) ? mods : [];
  if (currentOverlay?.type === "mods") {
    renderModsBody(currentOverlay.body, lastMods);
  }
}

export function normalizeInputUrl(raw) {
  const s = (raw || "").trim();
  if (!s) return null;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(s)) return s;
  if (/\s/.test(s)) {
    return `https://duckduckgo.com/?q=${encodeURIComponent(s)}`;
  }
  if (/^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/.*)?$/i.test(s)) {
    return `http://${s}`;
  }
  if (/^[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)+(:\d+)?(\/.*)?$/.test(s)) {
    return `https://${s}`;
  }
  return `https://duckduckgo.com/?q=${encodeURIComponent(s)}`;
}

function isUrlLike(raw) {
  const s = (raw || "").trim();
  if (!s || /\s/.test(s)) return false;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(s)) return true;
  if (/^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(\/.*)?$/i.test(s)) return true;
  return /^[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)+(:\d+)?(\/.*)?$/.test(s);
}

function getFocusableElements(container) {
  return Array.from(
    container.querySelectorAll(
      'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])'
    )
  ).filter((node) => !node.hidden && node.offsetParent !== null);
}

function mountOverlay(type, dialogEl) {
  const root = document.getElementById("overlay-root");
  if (!root) return;
  const prevFocus = currentOverlay
    ? currentOverlay.returnFocusEl
    : (document.activeElement && document.activeElement !== document.body ? document.activeElement : null);

  root.textContent = "";
  root.hidden = false;

  const backdrop = document.createElement("div");
  backdrop.className = "overlay-backdrop";
  backdrop.addEventListener("pointerdown", (ev) => {
    if (ev.target === backdrop) closeOverlay();
  });
  backdrop.addEventListener("keydown", (ev) => {
    if (ev.key !== "Tab" || ev.defaultPrevented) return;
    const focusables = getFocusableElements(dialogEl);
    if (!focusables.length) {
      ev.preventDefault();
      return;
    }
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement;
    if (ev.shiftKey) {
      if (active === first || !dialogEl.contains(active)) {
        ev.preventDefault();
        last.focus();
      }
    } else if (active === last || !dialogEl.contains(active)) {
      ev.preventDefault();
      first.focus();
    }
  });
  backdrop.appendChild(dialogEl);
  root.appendChild(backdrop);

  currentOverlay = { type, dialog: dialogEl, returnFocusEl: prevFocus };
  return currentOverlay;
}

export function openPalette(state, initialQuery = "", options = {}) {
  lastState = state;
  const isNewTabMode = options?.mode === "newtab";
  const dialog = document.createElement("div");
  dialog.className = "palette-dialog";
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.setAttribute("aria-label", isNewTabMode ? "New tab command bar" : "Command palette and URL bar");

  const inputRow = document.createElement("div");
  inputRow.className = "palette-input-row";
  inputRow.appendChild(createIcon(isNewTabMode ? "plus" : "search", "palette-search-icon"));

  const input = document.createElement("input");
  input.type = "text";
  input.className = "palette-input";
  input.placeholder = isNewTabMode
    ? "Search or enter URL for new tab..."
    : "Search, enter URL, or type a command...";
  input.value = initialQuery;
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "true");
  input.setAttribute("aria-controls", "palette-listbox");
  input.setAttribute("aria-label", isNewTabMode ? "URL or search for new tab" : "URL or command");
  inputRow.appendChild(input);

  if (isNewTabMode) {
    const modePill = document.createElement("span");
    modePill.className = "palette-mode-pill";
    modePill.textContent = "New Tab";
    inputRow.appendChild(modePill);
  }

  const hint = document.createElement("span");
  hint.className = "palette-kbd";
  hint.textContent = "Esc";
  inputRow.appendChild(hint);

  const list = document.createElement("div");
  list.id = "palette-listbox";
  list.className = "palette-list";
  list.setAttribute("role", "listbox");

  dialog.appendChild(inputRow);
  dialog.appendChild(list);

  mountOverlay("palette", dialog);

  let selectedIndex = 0;
  let items = [];
  let history = { query: "", visits: [] };
  let historyRequest = 0;
  let historyTimer = 0;

  const workspaceMap = new Map((state?.workspaces || []).map((w) => [w.id, w]));

  const buildCommands = () => {
    const cmds = [
      {
        kind: "command",
        icon: "plus",
        title: "New Tab",
        subtitle: "Open a new tab in current workspace",
        shortcut: "Ctrl+T",
        run: () => sendFn({ cmd: "tab.new", workspace: lastState?.activeWorkspace })
      },
      {
        kind: "command",
        icon: "sidebar",
        title: "Toggle Compact Mode",
        subtitle: lastState?.compact ? "Show sidebar" : "Hide sidebar until left edge hover",
        shortcut: "Ctrl+Alt+C",
        run: () => sendFn({ cmd: "compact.toggle" })
      },
      {
        kind: "command",
        icon: "activity",
        title: "Open Task Manager",
        subtitle: "Inspect CPU, RAM, GPU, I/O and tab sleep states",
        shortcut: "Shift+Esc",
        run: () => sendFn({ cmd: "tab.new", url: "inertial://taskmanager" })
      },
      {
        kind: "command",
        icon: "settings",
        title: "Open Settings",
        subtitle: "Agent control, sleep policy, battery saver",
        run: () => openSettings(lastState)
      },
      {
        kind: "command",
        icon: "mods",
        title: "Open Mods",
        subtitle: "Toggle live CSS mods",
        run: () => openMods()
      },
      {
        kind: "command",
        icon: "splitRow",
        title: "Split View",
        subtitle: "Open active tab alongside next tab",
        shortcut: "Ctrl+Alt+S",
        run: () => {
          if (handlers.splitWithNext) handlers.splitWithNext("row");
        }
      }
    ];

    if (lastState?.activeTab) {
      cmds.push({
        kind: "command",
        icon: "moon",
        title: "Sleep Active Tab",
        subtitle: "Discard the active tab to free memory",
        run: () => sendFn({ cmd: "tab.sleep", id: lastState.activeTab })
      });
    }

    (lastState?.workspaces || []).forEach((ws, i) => {
      cmds.push({
        kind: "command",
        icon: ws.icon || "globe",
        title: `Switch to workspace ${ws.name}`,
        subtitle: `Workspace ${i + 1}`,
        shortcut: i < 9 ? `Ctrl+${i + 1}` : "",
        run: () => sendFn({ cmd: "workspace.switch", id: ws.id })
      });
    });

    return cmds;
  };

  const computeItems = (qRaw) => {
    const q = qRaw.trim();
    const ql = q.toLowerCase();
    const out = [];

    if (q) {
      const targetUrl = normalizeInputUrl(q);
      const urlLike = isUrlLike(q);
      out.push({
        kind: "navigate",
        icon: urlLike ? "globe" : "search",
        title: isNewTabMode
          ? (urlLike ? `Open ${targetUrl}` : `Search for "${q}"`)
          : (urlLike ? `Go to ${targetUrl}` : `Search for "${q}"`),
        subtitle: isNewTabMode
          ? (urlLike ? "Open in new tab" : targetUrl)
          : (urlLike ? "Navigate active tab" : targetUrl),
        run: () => {
          if (isNewTabMode || !lastState?.activeTab) {
            sendFn({ cmd: "tab.new", url: targetUrl, workspace: lastState?.activeWorkspace });
          } else {
            sendFn({ cmd: "nav.go", id: lastState.activeTab, url: targetUrl });
          }
        }
      });
      if (urlLike) {
        out.push({
          kind: "glance",
          icon: "eye",
          title: `Glance ${targetUrl}`,
          subtitle: "Open floating preview over current page",
          run: () => sendFn({ cmd: "glance.open", url: targetUrl })
        });
      }
    } else if (isNewTabMode) {
      out.push({
        kind: "command",
        icon: "plus",
        title: "Open Blank New Tab",
        subtitle: "Create a new tab in current workspace",
        shortcut: "Enter",
        run: () => sendFn({ cmd: "tab.new", workspace: lastState?.activeWorkspace })
      });
    }

    const MAX_PALETTE_ITEMS = 50;
    const MAX_PALETTE_TABS = ql ? 40 : 30;
    const allTabs = lastState?.tabs || [];
    let matchedTabs = 0;
    let addedTabs = 0;

    for (const t of allTabs) {
      const ws = workspaceMap.get(t.workspace);
      if (ql) {
        const match =
          (t.title || "").toLowerCase().includes(ql) ||
          (t.url || "").toLowerCase().includes(ql) ||
          (ws?.name || "").toLowerCase().includes(ql);
        if (!match) continue;
      }
      matchedTabs++;
      if (addedTabs < MAX_PALETTE_TABS) {
        addedTabs++;
        out.push({
          kind: "tab",
          tab: t,
          title: t.title || t.url,
          subtitle: t.url,
          badge: ws ? ws.name : "",
          run: () => sendFn({ cmd: "tab.activate", id: t.id })
        });
      }
    }

    for (const b of lastState?.bookmarks || []) {
      if (out.length >= MAX_PALETTE_ITEMS) break;
      if (ql && !(b.title || "").toLowerCase().includes(ql) && !(b.url || "").toLowerCase().includes(ql)) continue;
      out.push({
        kind: "bookmark",
        tab: b,
        title: b.title || b.url,
        subtitle: b.url,
        badge: "Bookmark",
        run: () => sendFn({ cmd: "bookmark.open", id: b.id })
      });
    }

    const prefix = history.query.toLowerCase();
    if (ql && prefix && ql.includes(prefix)) {
      const shown = new Set(out.map((item) => item.subtitle));
      for (const v of history.visits) {
        if (out.length >= MAX_PALETTE_ITEMS) break;
        if (shown.has(v.url)) continue;
        if (!(v.title || "").toLowerCase().includes(ql) && !(v.url || "").toLowerCase().includes(ql)) continue;
        shown.add(v.url);
        out.push({
          kind: "history",
          icon: "history",
          title: v.title || v.url,
          subtitle: v.url,
          badge: "History",
          run: () => {
            if (isNewTabMode || !lastState?.activeTab) {
              sendFn({ cmd: "tab.new", url: v.url, workspace: lastState?.activeWorkspace });
            } else {
              sendFn({ cmd: "nav.go", id: lastState.activeTab, url: v.url });
            }
          }
        });
      }
    }

    const cmds = buildCommands().filter((c) => {
      if (!ql) return true;
      return c.title.toLowerCase().includes(ql) || c.subtitle.toLowerCase().includes(ql);
    });
    for (const cmd of cmds) {
      if (out.length >= MAX_PALETTE_ITEMS) break;
      out.push(cmd);
    }

    return { items: out.slice(0, MAX_PALETTE_ITEMS), truncatedTabs: Math.max(0, matchedTabs - addedTabs) };
  };

  const renderList = () => {
    const result = computeItems(input.value);
    items = result.items;
    if (selectedIndex >= items.length) selectedIndex = Math.max(0, items.length - 1);
    list.textContent = "";

    if (!items.length) {
      input.removeAttribute("aria-activedescendant");
      const empty = document.createElement("div");
      empty.className = "palette-empty";
      empty.textContent = "No matching tabs or commands";
      list.appendChild(empty);
      return;
    }

    const frag = document.createDocumentFragment();
    items.forEach((item, idx) => {
      const row = document.createElement("button");
      row.type = "button";
      row.id = `palette-opt-${idx}`;
      row.tabIndex = -1;
      row.className = "palette-item";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(idx === selectedIndex));
      if (idx === selectedIndex) row.classList.add("selected");

      if (item.kind === "tab" || item.kind === "bookmark") {
        row.appendChild(createFavicon(item.tab.favicon, item.tab.title, item.tab.url, "palette-icon"));
      } else {
        const ic = document.createElement("span");
        ic.className = "palette-icon";
        ic.appendChild(createIcon(item.icon || "globe"));
        row.appendChild(ic);
      }

      const text = document.createElement("span");
      text.className = "palette-item-text";
      const title = document.createElement("span");
      title.className = "palette-item-title";
      title.textContent = item.title;
      const sub = document.createElement("span");
      sub.className = "palette-item-sub";
      sub.textContent = item.subtitle;
      text.appendChild(title);
      text.appendChild(sub);
      row.appendChild(text);

      if (item.badge) {
        const badge = document.createElement("span");
        badge.className = "palette-badge";
        badge.textContent = item.badge;
        row.appendChild(badge);
      } else if (item.shortcut) {
        const sc = document.createElement("span");
        sc.className = "palette-kbd";
        sc.textContent = keyLabel(item.shortcut);
        row.appendChild(sc);
      }

      row.addEventListener("pointerenter", () => {
        selectedIndex = idx;
        updateSelection();
      });
      row.addEventListener("click", () => {
        closeOverlay();
        item.run();
      });

      frag.appendChild(row);
    });

    if (result.truncatedTabs > 0) {
      const more = document.createElement("div");
      more.className = "palette-empty";
      more.textContent = `${result.truncatedTabs} more tabs hidden — type to filter`;
      frag.appendChild(more);
    }

    list.appendChild(frag);
    input.setAttribute("aria-activedescendant", `palette-opt-${selectedIndex}`);
  };

  const updateSelection = () => {
    const rows = list.querySelectorAll(".palette-item");
    for (let i = 0; i < rows.length; i++) {
      const active = i === selectedIndex;
      rows[i].classList.toggle("selected", active);
      rows[i].setAttribute("aria-selected", String(active));
      if (active) {
        rows[i].scrollIntoView({ block: "nearest" });
        input.setAttribute("aria-activedescendant", rows[i].id);
      }
    }
  };

  const refreshHistory = () => {
    clearTimeout(historyTimer);
    const q = input.value.trim();
    if (!q) return;
    historyTimer = setTimeout(async () => {
      const mine = ++historyRequest;
      const visits = await sendFn({ cmd: "history.query", text: q, limit: 8 });
      if (mine !== historyRequest || !dialog.isConnected) return;
      history = { query: q, visits: Array.isArray(visits) ? visits : [] };
      renderList();
    }, 120);
  };

  input.addEventListener("input", () => {
    selectedIndex = 0;
    renderList();
    refreshHistory();
  });

  dialog.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && !ev.shiftKey) {
      ev.preventDefault();
      closeOverlay();
    } else if (ev.key === "Tab") {
      ev.preventDefault();
      if (items.length) {
        selectedIndex = ev.shiftKey
          ? (selectedIndex - 1 + items.length) % items.length
          : (selectedIndex + 1) % items.length;
        updateSelection();
      }
      if (document.activeElement !== input) input.focus();
    } else if (ev.key === "ArrowDown") {
      ev.preventDefault();
      if (items.length) {
        selectedIndex = (selectedIndex + 1) % items.length;
        updateSelection();
      }
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      if (items.length) {
        selectedIndex = (selectedIndex - 1 + items.length) % items.length;
        updateSelection();
      }
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      const chosen = items[selectedIndex];
      if (chosen) {
        closeOverlay();
        chosen.run();
      }
    }
  });

  renderList();
  refreshHistory();
  input.focus();
  input.select();
}

function makePanelShell(title, iconName) {
  const dialog = document.createElement("div");
  dialog.className = "modal-dialog";
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  dialog.setAttribute("aria-label", title);

  const head = document.createElement("div");
  head.className = "modal-header";

  const heading = document.createElement("div");
  heading.className = "modal-title";
  heading.appendChild(createIcon(iconName));
  const span = document.createElement("span");
  span.textContent = title;
  heading.appendChild(span);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "icon-btn";
  closeBtn.setAttribute("aria-label", `Close ${title}`);
  closeBtn.appendChild(createIcon("close"));
  closeBtn.addEventListener("click", closeOverlay);

  head.appendChild(heading);
  head.appendChild(closeBtn);

  const body = document.createElement("div");
  body.className = "modal-body";

  dialog.appendChild(head);
  dialog.appendChild(body);
  dialog.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && !ev.shiftKey) {
      ev.preventDefault();
      closeOverlay();
    }
  });

  return { dialog, body, closeBtn };
}

function updateSwitchState(btn, checked) {
  const on = Boolean(checked);
  btn.classList.toggle("on", on);
  btn.setAttribute("aria-checked", String(on));
}

function createSwitch(checked, labelText, onChange) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "switch";
  btn.setAttribute("role", "switch");
  btn.setAttribute("aria-label", labelText);
  updateSwitchState(btn, checked);
  const thumb = document.createElement("span");
  thumb.className = "switch-thumb";
  btn.appendChild(thumb);
  btn.addEventListener("click", () => {
    const next = btn.getAttribute("aria-checked") !== "true";
    onChange(next);
  });
  return btn;
}

function renderSettingsBody(body, state) {
  const settings = state?.settings || {};

  if (body._controls) {
    updateSwitchState(body._controls.agentSwitch, Boolean(state?.agentEnabled));
    body._controls.sleepSelect.value = settings.sleepAggressiveness || "balanced";
    body._controls.batSelect.value = settings.batterySaverBehaviour || "auto";
    body._controls.reduceCb.checked = settings.reduceAnimationsOnBatterySaver !== false;
    updateSwitchState(body._controls.compactSwitch, Boolean(state?.compact));
    return;
  }

  body.textContent = "";

  const addRow = (title, desc, control) => {
    const row = document.createElement("div");
    row.className = "setting-row";
    const info = document.createElement("div");
    info.className = "setting-info";
    const t = document.createElement("div");
    t.className = "setting-name";
    t.textContent = title;
    const d = document.createElement("div");
    d.className = "setting-desc";
    d.textContent = desc;
    info.appendChild(t);
    info.appendChild(d);
    row.appendChild(info);
    row.appendChild(control);
    body.appendChild(row);
  };

  const agentSwitch = createSwitch(Boolean(state?.agentEnabled), "Toggle agent control", (next) => {
    sendFn({ cmd: "agent.toggle", enabled: next });
  });
  addRow(
    "Agent Control",
    IS_MAC
      ? "Allow local CLI agents to connect through an authenticated local socket."
      : "Allow local CLI agents to connect via authenticated Windows named pipe.",
    agentSwitch
  );

  const sleepSelect = document.createElement("select");
  sleepSelect.className = "field-select";
  sleepSelect.setAttribute("aria-label", "Sleep aggressiveness");
  for (const [val, label] of [
    ["off", "Off"],
    ["relaxed", "Relaxed"],
    ["balanced", "Balanced"],
    ["aggressive", "Aggressive"]
  ]) {
    const opt = document.createElement("option");
    opt.value = val;
    opt.textContent = label;
    if ((settings.sleepAggressiveness || "balanced") === val) opt.selected = true;
    sleepSelect.appendChild(opt);
  }
  sleepSelect.addEventListener("change", () => {
    sendFn({ cmd: "settings.set", key: "sleepAggressiveness", value: sleepSelect.value });
  });
  addRow(
    "Sleep Aggressiveness",
    "Controls how quickly idle background tabs throttle, freeze, and discard.",
    sleepSelect
  );

  const batSelect = document.createElement("select");
  batSelect.className = "field-select";
  batSelect.setAttribute("aria-label", "Battery saver behaviour");
  for (const [val, label] of [
    ["auto", IS_MAC ? "Auto (follow Low Power Mode)" : "Auto (follow Windows)"],
    ["always", "Always on"],
    ["never", "Never"]
  ]) {
    const opt = document.createElement("option");
    opt.value = val;
    opt.textContent = label;
    if ((settings.batterySaverBehaviour || "auto") === val) opt.selected = true;
    batSelect.appendChild(opt);
  }
  batSelect.addEventListener("change", () => {
    sendFn({ cmd: "settings.set", key: "batterySaverBehaviour", value: batSelect.value });
  });
  addRow(
    "Battery Saver Behaviour",
    "Tightens sleep budgets and reduces power draw on battery.",
    batSelect
  );

  const reduceLabel = document.createElement("label");
  reduceLabel.className = "checkbox-wrap";
  const reduceCb = document.createElement("input");
  reduceCb.type = "checkbox";
  reduceCb.checked = settings.reduceAnimationsOnBatterySaver !== false;
  reduceCb.addEventListener("change", () => {
    sendFn({ cmd: "settings.set", key: "reduceAnimationsOnBatterySaver", value: reduceCb.checked });
  });
  reduceLabel.appendChild(reduceCb);
  const reduceTxt = document.createElement("span");
  reduceTxt.textContent = "Enabled";
  reduceLabel.appendChild(reduceTxt);
  addRow(
    "Reduce Animations on Battery Saver",
    IS_MAC ? "Disable UI motion transitions while Low Power Mode is on." : "Disable UI motion transitions while Windows battery saver is active.",
    reduceLabel
  );

  const compactSwitch = createSwitch(Boolean(state?.compact), "Toggle compact mode", () => {
    sendFn({ cmd: "compact.toggle" });
  });
  addRow(
    "Compact Mode",
    "Hide sidebar until hovering the left edge.",
    compactSwitch
  );

  body._controls = { agentSwitch, sleepSelect, batSelect, reduceCb, compactSwitch };
}

export function openSettings(state) {
  lastState = state || lastState;
  const { dialog, body, closeBtn } = makePanelShell("Settings", "settings");
  const entry = mountOverlay("settings", dialog);
  entry.body = body;
  renderSettingsBody(body, lastState);
  closeBtn.focus();
}

function renderModsBody(body, mods) {
  const focusedFile = body.contains(document.activeElement)
    ? document.activeElement?.dataset?.modFile || null
    : null;
  const existingMap = body._modRows;
  const nextFiles = mods.map((m) => m.file);
  const sameFiles =
    existingMap &&
    existingMap.size === nextFiles.length &&
    nextFiles.every((file) => existingMap.has(file));

  if (sameFiles && nextFiles.length > 0) {
    for (const mod of mods) {
      const entry = existingMap.get(mod.file);
      if (!entry) continue;
      const previewText = (mod.css || "").replace(/\s+/g, " ").trim().slice(0, 96);
      if (entry.preview.textContent !== previewText) {
        entry.preview.textContent = previewText;
      }
      updateSwitchState(entry.sw, Boolean(mod.enabled));
    }
    return;
  }

  body.textContent = "";
  const desc = document.createElement("p");
  desc.className = "modal-note";
  desc.textContent = IS_MAC
    ? "CSS files in ~/Library/Application Support/Inertial/mods/ apply to the browser chrome."
    : "CSS files in %APPDATA%\\Inertial\\mods\\ apply live to the browser chrome.";
  body.appendChild(desc);

  if (!mods.length) {
    body._modRows = new Map();
    const empty = document.createElement("div");
    empty.className = "modal-empty";
    empty.textContent = "No CSS mods installed.";
    body.appendChild(empty);
    return;
  }

  const rowMap = new Map();
  let refocusBtn = null;

  for (const mod of mods) {
    const row = document.createElement("div");
    row.className = "mod-row";

    const info = document.createElement("div");
    info.className = "mod-info";
    const name = document.createElement("div");
    name.className = "mod-name";
    name.textContent = mod.file;
    const preview = document.createElement("code");
    preview.className = "mod-preview";
    preview.textContent = (mod.css || "").replace(/\s+/g, " ").trim().slice(0, 96);
    info.appendChild(name);
    info.appendChild(preview);

    const sw = createSwitch(Boolean(mod.enabled), `Toggle ${mod.file}`, (next) => {
      sendFn({ cmd: "mods.toggle", file: mod.file, enabled: next });
    });
    sw.dataset.modFile = mod.file;
    if (focusedFile && mod.file === focusedFile) {
      refocusBtn = sw;
    }

    row.appendChild(info);
    row.appendChild(sw);
    body.appendChild(row);
    rowMap.set(mod.file, { row, preview, sw });
  }

  body._modRows = rowMap;
  if (refocusBtn) {
    refocusBtn.focus({ preventScroll: true });
  }
}

function renderBookmarksBody(body, state) {
  body.textContent = "";
  const bookmarks = state?.bookmarks || [];
  if (!bookmarks.length) {
    const empty = document.createElement("div");
    empty.className = "modal-empty";
    empty.textContent = `No bookmarks yet. Press ${keyLabel("Ctrl+D")} or the star to bookmark the current page.`;
    body.appendChild(empty);
    return;
  }
  for (const bookmark of bookmarks) {
    const { row } = listRow(
      createFavicon(bookmark.favicon, bookmark.title, bookmark.url, "palette-icon"),
      bookmark.title || bookmark.url,
      bookmark.url,
      () => {
        sendFn({ cmd: "bookmark.open", id: bookmark.id });
        closeOverlay(false);
      }
    );
    row.appendChild(rowButton("trash", "Remove bookmark", () => sendFn({ cmd: "bookmark.remove", id: bookmark.id })));
    body.appendChild(row);
  }
}

export function openBookmarks() {
  const { dialog, body, closeBtn } = makePanelShell("Bookmarks", "book");
  const entry = mountOverlay("bookmarks", dialog);
  entry.body = body;
  renderBookmarksBody(body, lastState);
  closeBtn.focus();
}

function formatBytes(bytes) {
  if (!(bytes > 0)) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const power = Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const value = bytes / 1024 ** power;
  return `${value >= 10 || power === 0 ? Math.round(value) : value.toFixed(1)} ${units[power]}`;
}

function listRow(faviconSource, titleText, detailText, onOpen) {
  const row = document.createElement("div");
  row.className = "mod-row";
  const open = document.createElement("button");
  open.type = "button";
  open.className = "bookmark-open";
  if (faviconSource) open.appendChild(faviconSource);
  const info = document.createElement("div");
  info.className = "mod-info";
  const name = document.createElement("div");
  name.className = "mod-name";
  name.textContent = titleText;
  const detail = document.createElement("code");
  detail.className = "mod-preview";
  detail.textContent = detailText;
  info.appendChild(name);
  info.appendChild(detail);
  open.appendChild(info);
  if (onOpen) open.addEventListener("click", onOpen);
  else open.disabled = true;
  row.appendChild(open);
  return { row, info };
}

function rowButton(icon, label, onClick) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "icon-btn";
  btn.setAttribute("aria-label", label);
  btn.title = label;
  btn.appendChild(createIcon(icon));
  btn.addEventListener("click", onClick);
  return btn;
}

function renderHistoryList(list, visits) {
  list.textContent = "";
  if (!visits.length) {
    const empty = document.createElement("div");
    empty.className = "modal-empty";
    empty.textContent = "No history.";
    list.appendChild(empty);
    return;
  }
  for (const visit of visits) {
    const when = new Date(visit.time).toLocaleString([], { dateStyle: "medium", timeStyle: "short" });
    const { row } = listRow(
      createFavicon("", visit.title, visit.url, "palette-icon"),
      visit.title || visit.url,
      `${when} · ${visit.url}`,
      () => {
        sendFn({ cmd: "tab.new", url: visit.url });
        closeOverlay(false);
      }
    );
    row.appendChild(rowButton("trash", "Remove from history", () => {
      sendFn({ cmd: "history.remove", url: visit.url });
      row.remove();
    }));
    list.appendChild(row);
  }
}

export function openHistory() {
  const { dialog, body } = makePanelShell("History", "history");
  mountOverlay("history", dialog);
  const search = document.createElement("input");
  search.type = "search";
  search.className = "field-input";
  search.placeholder = "Search history";
  search.setAttribute("aria-label", "Search history");
  const clear = document.createElement("button");
  clear.type = "button";
  clear.className = "btn-secondary";
  clear.textContent = "Clear history";
  const list = document.createElement("div");
  body.appendChild(search);
  body.appendChild(list);
  body.appendChild(clear);
  let request = 0;
  const refresh = async () => {
    const mine = ++request;
    const visits = await sendFn({ cmd: "history.query", text: search.value.trim(), limit: 300 });
    if (mine === request) renderHistoryList(list, Array.isArray(visits) ? visits : []);
  };
  let timer = 0;
  search.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(refresh, 150);
  });
  clear.addEventListener("click", () => {
    if (clear.dataset.confirm !== "1") {
      clear.dataset.confirm = "1";
      clear.textContent = "Click again to clear all history";
      return;
    }
    sendFn({ cmd: "history.clear" });
    renderHistoryList(list, []);
    delete clear.dataset.confirm;
    clear.textContent = "Clear history";
  });
  refresh();
  search.focus();
}

function downloadStatus(download) {
  if (download.state === "progress") {
    const total = download.total > 0 ? formatBytes(download.total) : "unknown size";
    return `${formatBytes(download.received)} of ${total}`;
  }
  if (download.state === "complete") return `${formatBytes(download.total || download.received)} · Done`;
  return download.state === "canceled" ? "Canceled" : "Interrupted";
}

function renderDownloadsBody(body, downloads) {
  body.textContent = "";
  if (!downloads.length) {
    const empty = document.createElement("div");
    empty.className = "modal-empty";
    empty.textContent = "No downloads.";
    body.appendChild(empty);
    return;
  }
  for (const download of downloads) {
    const done = download.state === "complete";
    const { row, info } = listRow(
      null,
      download.name || download.url,
      downloadStatus(download),
      done ? () => sendFn({ cmd: "downloads.open", id: download.id }) : null
    );
    if (download.state === "progress") {
      const bar = document.createElement("progress");
      bar.className = "download-progress";
      bar.max = 100;
      if (download.total > 0) bar.value = Math.round((download.received / download.total) * 100);
      bar.setAttribute("aria-label", `${download.name} progress`);
      info.appendChild(bar);
      row.appendChild(rowButton("close", "Cancel download", () => sendFn({ cmd: "downloads.cancel", id: download.id })));
    } else if (done) {
      row.appendChild(rowButton("folderOpen", IS_MAC ? "Show in Finder" : "Show in folder", () => sendFn({ cmd: "downloads.show", id: download.id })));
    }
    body.appendChild(row);
  }
  if (downloads.some((d) => d.state !== "progress")) {
    const clear = document.createElement("button");
    clear.type = "button";
    clear.className = "btn-secondary";
    clear.textContent = "Clear finished";
    clear.addEventListener("click", () => sendFn({ cmd: "downloads.clear" }));
    body.appendChild(clear);
  }
}

export function openDownloads() {
  const { dialog, body, closeBtn } = makePanelShell("Downloads", "download");
  const entry = mountOverlay("downloads", dialog);
  entry.body = body;
  renderDownloadsBody(body, lastDownloads);
  sendFn({ cmd: "downloads.list" }).then((downloads) => {
    if (Array.isArray(downloads)) syncPanelsDownloads(downloads);
  });
  closeBtn.focus();
}

export function openMods(mods = null) {
  if (mods) lastMods = mods;
  const { dialog, body, closeBtn } = makePanelShell("Mods", "mods");
  const entry = mountOverlay("mods", dialog);
  entry.body = body;
  renderModsBody(body, lastMods);
  sendFn({ cmd: "mods.list" });
  closeBtn.focus();
}

const THEME_PRESETS = [
  {
    name: "Cobalt",
    theme: { accent: "#7aa2ff", gradient: ["#121728", "#1c233d", "#261d3a"], grain: 0.2, mode: "dark" }
  },
  {
    name: "Pine",
    theme: { accent: "#4fd1a5", gradient: ["#0f1e1a", "#162b25", "#13232e"], grain: 0.18, mode: "dark" }
  },
  {
    name: "Ember",
    theme: { accent: "#f59e56", gradient: ["#1c1317", "#2b1b1d", "#211c26"], grain: 0.24, mode: "dark" }
  },
  {
    name: "Plum",
    theme: { accent: "#d48cff", gradient: ["#1b1224", "#2b1a36"], grain: 0.22, mode: "dark" }
  },
  {
    name: "Obsidian",
    theme: { accent: "#7dd3fc", gradient: ["#12151c", "#1e2430"], grain: 0.14, mode: "dark" }
  },
  {
    name: "Mist",
    theme: { accent: "#1d56d8", gradient: ["#edf2fa", "#e2ebf7", "#ebe8f7"], grain: 0.12, mode: "light" }
  },
  {
    name: "Sage",
    theme: { accent: "#12734f", gradient: ["#edf5f0", "#e1efe7", "#e8f0f3"], grain: 0.14, mode: "light" }
  },
  {
    name: "Linen",
    theme: { accent: "#a64a08", gradient: ["#f7f2ea", "#efe6d8"], grain: 0.16, mode: "light" }
  }
];

export function openWorkspaceDialog(mode, workspace = null) {
  const isEdit = mode === "edit" && workspace;
  const { dialog, body } = makePanelShell(
    isEdit ? `Edit ${workspace.name}` : "New Workspace",
    isEdit ? workspace.icon || "globe" : "plus"
  );
  mountOverlay("workspace", dialog);

  const form = document.createElement("form");
  form.className = "ws-form";
  form.noValidate = true;

  const theme = isEdit
    ? workspace.theme
    : { accent: "#6d8cff", gradient: ["#181c2e", "#242a46", "#2b2040"], grain: 0.2, mode: "dark" };

  let selectedIcon = isEdit ? workspace.icon || "globe" : "sparkles";
  let selectedMode = theme.mode || "auto";
  const gradColors = [...(theme.gradient || ["#181c2e", "#242a46"])];
  while (gradColors.length < 2) gradColors.push("#242a46");
  let useThirdStop = gradColors.length >= 3;
  if (gradColors.length < 3) gradColors.push("#2b2040");

  const nameLabel = document.createElement("label");
  nameLabel.className = "form-field";
  nameLabel.innerHTML = '<span class="form-label">Name</span>';
  const nameInput = document.createElement("input");
  nameInput.type = "text";
  nameInput.className = "field-input";
  nameInput.required = true;
  nameInput.value = isEdit ? workspace.name : "";
  nameInput.placeholder = "Workspace name";
  const nameError = document.createElement("div");
  nameError.className = "form-error error";
  nameError.setAttribute("role", "alert");
  nameError.hidden = true;
  nameInput.addEventListener("input", () => {
    if (nameInput.value.trim()) {
      nameError.hidden = true;
      nameError.textContent = "";
      nameInput.removeAttribute("aria-invalid");
    }
  });
  nameLabel.appendChild(nameInput);
  nameLabel.appendChild(nameError);
  form.appendChild(nameLabel);

  const iconField = document.createElement("div");
  iconField.className = "form-field";
  const iconLbl = document.createElement("span");
  iconLbl.className = "form-label";
  iconLbl.textContent = "Icon";
  iconField.appendChild(iconLbl);

  const iconGrid = document.createElement("div");
  iconGrid.className = "icon-picker-grid";
  for (const ic of WORKSPACE_ICONS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "icon-pick-btn";
    b.setAttribute("aria-label", ic);
    b.setAttribute("aria-pressed", String(ic === selectedIcon));
    if (ic === selectedIcon) b.classList.add("selected");
    b.appendChild(createIcon(ic));
    b.addEventListener("click", () => {
      selectedIcon = ic;
      iconGrid.querySelectorAll(".icon-pick-btn").forEach((el) => {
        const active = el === b;
        el.classList.toggle("selected", active);
        el.setAttribute("aria-pressed", String(active));
      });
    });
    iconGrid.appendChild(b);
  }
  iconField.appendChild(iconGrid);
  form.appendChild(iconField);

  const presetField = document.createElement("div");
  presetField.className = "form-field";
  const presetLbl = document.createElement("span");
  presetLbl.className = "form-label";
  presetLbl.textContent = "Presets";
  presetField.appendChild(presetLbl);

  const presetGrid = document.createElement("div");
  presetGrid.className = "icon-picker-grid";
  presetGrid.setAttribute("role", "group");
  presetGrid.setAttribute("aria-label", "Theme presets");
  presetGrid.style.gridTemplateColumns = "repeat(4, minmax(0, 1fr))";
  presetField.appendChild(presetGrid);
  form.appendChild(presetField);

  const colorsRow = document.createElement("div");
  colorsRow.className = "color-fields-row";

  const makeColorField = (label, value) => {
    const wrap = document.createElement("label");
    wrap.className = "color-chip-field";
    const input = document.createElement("input");
    input.type = "color";
    input.value = value;
    const txt = document.createElement("span");
    txt.textContent = label;
    wrap.appendChild(input);
    wrap.appendChild(txt);
    return { wrap, input };
  };

  const accentField = makeColorField("Accent", theme.accent || "#6d8cff");
  const stop1 = makeColorField("Start", gradColors[0]);
  const stop2 = makeColorField("Mid", gradColors[1]);
  const stop3 = makeColorField("End", gradColors[2]);
  stop3.wrap.hidden = !useThirdStop;

  colorsRow.appendChild(accentField.wrap);
  colorsRow.appendChild(stop1.wrap);
  colorsRow.appendChild(stop2.wrap);
  colorsRow.appendChild(stop3.wrap);

  const thirdToggle = document.createElement("button");
  thirdToggle.type = "button";
  thirdToggle.className = "btn-subtle";
  thirdToggle.textContent = useThirdStop ? "2 colors" : "+3rd";
  colorsRow.appendChild(thirdToggle);
  form.appendChild(colorsRow);

  const grainField = document.createElement("label");
  grainField.className = "form-field";
  const grainTop = document.createElement("div");
  grainTop.className = "form-label-row";
  const grainLbl = document.createElement("span");
  grainLbl.className = "form-label";
  grainLbl.textContent = "Surface Grain";
  const grainVal = document.createElement("span");
  grainVal.className = "form-value";
  grainVal.textContent = `${Math.round((theme.grain ?? 0.2) * 100)}%`;
  grainTop.appendChild(grainLbl);
  grainTop.appendChild(grainVal);

  const grainInput = document.createElement("input");
  grainInput.type = "range";
  grainInput.min = "0";
  grainInput.max = "1";
  grainInput.step = "0.02";
  grainInput.value = String(theme.grain ?? 0.2);
  grainField.appendChild(grainTop);
  grainField.appendChild(grainInput);
  form.appendChild(grainField);

  const modeField = document.createElement("div");
  modeField.className = "form-field";
  const modeLbl = document.createElement("span");
  modeLbl.className = "form-label";
  modeLbl.textContent = "Appearance";
  modeField.appendChild(modeLbl);

  const seg = document.createElement("div");
  seg.className = "segmented";
  const modeButtons = [];
  const setMode = (nextMode) => {
    selectedMode = nextMode;
    for (const btn of modeButtons) {
      const active = btn.dataset.mode === selectedMode;
      btn.classList.toggle("selected", active);
      btn.setAttribute("aria-pressed", String(active));
    }
  };
  for (const m of ["auto", "light", "dark"]) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "seg-btn";
    b.dataset.mode = m;
    b.textContent = m[0].toUpperCase() + m.slice(1);
    b.setAttribute("aria-pressed", String(m === selectedMode));
    if (m === selectedMode) b.classList.add("selected");
    b.addEventListener("click", () => {
      setMode(m);
      syncPresetSelection();
    });
    modeButtons.push(b);
    seg.appendChild(b);
  }
  modeField.appendChild(seg);
  form.appendChild(modeField);

  const presetEntries = [];
  const matchesPreset = (presetTheme) => {
    if (accentField.input.value.toLowerCase() !== presetTheme.accent.toLowerCase()) return false;
    if (selectedMode !== presetTheme.mode) return false;
    if (Math.abs(Number(grainInput.value) - presetTheme.grain) > 0.005) return false;
    const currentGrad = useThirdStop
      ? [stop1.input.value, stop2.input.value, stop3.input.value]
      : [stop1.input.value, stop2.input.value];
    if (currentGrad.length !== presetTheme.gradient.length) return false;
    for (let i = 0; i < currentGrad.length; i++) {
      if (currentGrad[i].toLowerCase() !== presetTheme.gradient[i].toLowerCase()) return false;
    }
    return true;
  };

  const syncPresetSelection = () => {
    for (const entry of presetEntries) {
      const matched = matchesPreset(entry.preset.theme);
      entry.btn.classList.toggle("selected", matched);
      entry.btn.setAttribute("aria-pressed", String(matched));
      entry.btn.style.boxShadow = matched ? "0 0 0 1px var(--accent)" : "";
    }
  };

  for (const preset of THEME_PRESETS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "icon-pick-btn";
    b.title = preset.name;
    b.setAttribute("aria-label", preset.name);
    b.setAttribute("aria-pressed", "false");
    b.style.background = `linear-gradient(145deg, ${preset.theme.gradient.join(", ")})`;
    b.style.color = preset.theme.mode === "dark" ? "#f3f5fa" : "#131824";
    b.style.gap = "6px";
    b.style.padding = "0 8px";
    b.style.fontSize = "var(--font-size-xs)";
    b.style.fontWeight = "500";

    const dot = document.createElement("span");
    dot.setAttribute("aria-hidden", "true");
    dot.style.width = "8px";
    dot.style.height = "8px";
    dot.style.borderRadius = "999px";
    dot.style.background = preset.theme.accent;
    dot.style.flexShrink = "0";

    const label = document.createElement("span");
    label.textContent = preset.name;
    label.style.overflow = "hidden";
    label.style.textOverflow = "ellipsis";
    label.style.whiteSpace = "nowrap";

    b.appendChild(dot);
    b.appendChild(label);
    b.addEventListener("click", () => {
      const t = preset.theme;
      accentField.input.value = t.accent;
      stop1.input.value = t.gradient[0];
      stop2.input.value = t.gradient[1];
      useThirdStop = t.gradient.length >= 3;
      if (useThirdStop) stop3.input.value = t.gradient[2];
      stop3.wrap.hidden = !useThirdStop;
      thirdToggle.textContent = useThirdStop ? "2 colors" : "+3rd";
      grainInput.value = String(t.grain);
      grainVal.textContent = `${Math.round(t.grain * 100)}%`;
      setMode(t.mode);
      syncPresetSelection();
    });
    presetEntries.push({ preset, btn: b });
    presetGrid.appendChild(b);
  }

  for (const inputEl of [accentField.input, stop1.input, stop2.input, stop3.input]) {
    inputEl.addEventListener("input", syncPresetSelection);
    inputEl.addEventListener("change", syncPresetSelection);
  }

  thirdToggle.addEventListener("click", () => {
    useThirdStop = !useThirdStop;
    stop3.wrap.hidden = !useThirdStop;
    thirdToggle.textContent = useThirdStop ? "2 colors" : "+3rd";
    syncPresetSelection();
  });

  grainInput.addEventListener("input", () => {
    grainVal.textContent = `${Math.round(Number(grainInput.value) * 100)}%`;
    syncPresetSelection();
  });

  syncPresetSelection();

  const actions = document.createElement("div");
  actions.className = "modal-actions";
  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "btn-secondary";
  cancelBtn.textContent = "Cancel";
  cancelBtn.addEventListener("click", closeOverlay);

  const saveBtn = document.createElement("button");
  saveBtn.type = "submit";
  saveBtn.className = "btn-primary";
  saveBtn.textContent = isEdit ? "Save Changes" : "Create Workspace";

  actions.appendChild(cancelBtn);
  actions.appendChild(saveBtn);
  form.appendChild(actions);

  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const name = nameInput.value.trim();
    if (!name) {
      nameError.textContent = "Please enter a workspace name.";
      nameError.hidden = false;
      nameInput.setAttribute("aria-invalid", "true");
      nameInput.focus();
      return;
    }
    const gradient = useThirdStop
      ? [stop1.input.value, stop2.input.value, stop3.input.value]
      : [stop1.input.value, stop2.input.value];
    const nextTheme = {
      accent: accentField.input.value,
      gradient,
      grain: Number(grainInput.value),
      mode: selectedMode
    };
    if (isEdit) {
      sendFn({ cmd: "workspace.update", id: workspace.id, name, icon: selectedIcon, theme: nextTheme });
    } else {
      sendFn({ cmd: "workspace.create", name, icon: selectedIcon, theme: nextTheme });
    }
    closeOverlay();
  });

  body.appendChild(form);
  nameInput.focus();
  nameInput.select();
}

export function openPromptDialog({ title, label, value = "", placeholder = "", submitLabel = "Save", onSubmit }) {
  const { dialog, body } = makePanelShell(title, "edit");
  mountOverlay("prompt", dialog);

  const form = document.createElement("form");
  form.className = "ws-form";
  form.noValidate = true;

  const field = document.createElement("label");
  field.className = "form-field";
  const lbl = document.createElement("span");
  lbl.className = "form-label";
  lbl.textContent = label;
  const input = document.createElement("input");
  input.type = "text";
  input.className = "field-input";
  input.required = true;
  input.value = value;
  input.placeholder = placeholder;
  const errEl = document.createElement("div");
  errEl.className = "form-error error";
  errEl.setAttribute("role", "alert");
  errEl.hidden = true;
  input.addEventListener("input", () => {
    if (input.value.trim()) {
      errEl.hidden = true;
      errEl.textContent = "";
      input.removeAttribute("aria-invalid");
    }
  });
  field.appendChild(lbl);
  field.appendChild(input);
  field.appendChild(errEl);
  form.appendChild(field);

  const actions = document.createElement("div");
  actions.className = "modal-actions";
  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "btn-secondary";
  cancelBtn.textContent = "Cancel";
  cancelBtn.addEventListener("click", closeOverlay);

  const okBtn = document.createElement("button");
  okBtn.type = "submit";
  okBtn.className = "btn-primary";
  okBtn.textContent = submitLabel;

  actions.appendChild(cancelBtn);
  actions.appendChild(okBtn);
  form.appendChild(actions);

  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const v = input.value.trim();
    if (!v) {
      errEl.textContent = `Please enter a ${label.toLowerCase()}.`;
      errEl.hidden = false;
      input.setAttribute("aria-invalid", "true");
      input.focus();
      return;
    }
    closeOverlay();
    onSubmit(v);
  });

  body.appendChild(form);
  input.focus();
  input.select();
}
