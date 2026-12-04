import { WORKSPACE_ICONS, createFavicon, createIcon } from "./icons.js";

const HOLE_SHADOW_PAD = 24;

let currentOverlay = null;
let closingOverlay = null;
let overlaySeq = 0;
let lastState = null;
let lastMods = [];
let sendFn = () => {};
let handlers = {};

function dispatchHoles(source, rects) {
  window.dispatchEvent(
    new CustomEvent("inertial:holes", {
      detail: { source, rects }
    })
  );
}

function computeHoleRect(dialogEl, pad = HOLE_SHADOW_PAD) {
  if (!dialogEl || !dialogEl.isConnected) return null;
  const w = dialogEl.offsetWidth;
  const h = dialogEl.offsetHeight;
  if (w <= 0 || h <= 0) return null;
  let x = dialogEl.offsetLeft;
  let y = dialogEl.offsetTop;
  let parent = dialogEl.offsetParent;
  while (parent && parent !== document.body && parent !== document.documentElement) {
    x += parent.offsetLeft;
    y += parent.offsetTop;
    parent = parent.offsetParent;
  }
  const vw = window.innerWidth || document.documentElement.clientWidth || 0;
  const vh = window.innerHeight || document.documentElement.clientHeight || 0;
  const rx = Math.max(0, Math.round(x - pad));
  const ry = Math.max(0, Math.round(y - pad));
  const right = Math.min(vw, Math.round(x + w + pad));
  const bottom = Math.min(vh, Math.round(y + h + pad));
  const width = Math.max(0, right - rx);
  const height = Math.max(0, bottom - ry);
  if (width <= 0 || height <= 0) return null;
  const rawRadius = parseFloat(getComputedStyle(dialogEl).borderTopLeftRadius) || 16;
  const radius = Math.min(Math.round(rawRadius + pad), Math.floor(Math.min(width, height) / 2));
  return { x: rx, y: ry, width, height, radius };
}

function parseTransitionDurationMs(node) {
  const cs = getComputedStyle(node);
  if (cs.transitionProperty === "none") return 0;
  const durs = (cs.transitionDuration || "0s").split(",");
  const delays = (cs.transitionDelay || "0s").split(",");
  let maxMs = 0;
  for (let i = 0; i < durs.length; i++) {
    const durStr = durs[i].trim();
    const delStr = delays[i % delays.length].trim();
    const d = parseFloat(durStr) || 0;
    const del = parseFloat(delStr) || 0;
    const durMs = durStr.endsWith("ms") ? d : d * 1000;
    const delMs = delStr.endsWith("ms") ? del : del * 1000;
    const total = durMs + delMs;
    if (total > maxMs) maxMs = total;
  }
  return maxMs;
}

function cleanupOverlayObservers(entry) {
  if (!entry) return;
  if (entry.openRaf) {
    cancelAnimationFrame(entry.openRaf);
    entry.openRaf = 0;
  }
  if (entry.holeRaf) {
    cancelAnimationFrame(entry.holeRaf);
    entry.holeRaf = 0;
  }
  if (entry.resizeObserver) {
    entry.resizeObserver.disconnect();
    entry.resizeObserver = null;
  }
  if (entry.onWindowResize) {
    window.removeEventListener("resize", entry.onWindowResize);
    entry.onWindowResize = null;
  }
}

export function initPanels(send, panelHandlers) {
  sendFn = send;
  handlers = panelHandlers || {};
}

export function isOverlayOpen() {
  return currentOverlay !== null;
}

export function closeOverlay(restoreFocus = true) {
  const entry = currentOverlay;
  if (!entry) return;
  currentOverlay = null;
  entry.closing = true;
  cleanupOverlayObservers(entry);

  const shouldRestoreFocus = restoreFocus !== false;
  const target = entry.returnFocusEl || null;
  const root = document.getElementById("overlay-root");
  const seq = entry.seq;
  let done = false;
  let fallbackTimer = 0;

  const finalize = (clearDomAndHole) => {
    if (done) return;
    done = true;
    if (fallbackTimer) {
      clearTimeout(fallbackTimer);
      fallbackTimer = 0;
    }
    entry.dialog.removeEventListener("transitionend", onTransitionEnd);
    if (closingOverlay && closingOverlay.seq === seq) {
      closingOverlay = null;
    }
    if (clearDomAndHole) {
      if (root && overlaySeq === seq) {
        root.textContent = "";
        root.hidden = true;
      }
      dispatchHoles(entry.holeSource, []);
      if (shouldRestoreFocus && target && target.isConnected && typeof target.focus === "function") {
        target.focus();
      }
    }
  };

  const onTransitionEnd = (ev) => {
    if (ev.target !== entry.dialog) return;
    if (ev.propertyName !== "opacity" && ev.propertyName !== "transform") return;
    finalize(true);
  };

  const wasOpen = entry.backdrop.classList.contains("is-open");
  entry.backdrop.classList.remove("is-open");
  entry.backdrop.classList.add("is-closing");

  const durationMs = wasOpen ? parseTransitionDurationMs(entry.dialog) : 0;
  if (durationMs <= 0) {
    finalize(true);
    return;
  }

  closingOverlay = {
    seq,
    entry,
    cancel(nextHoleSource) {
      finalize(false);
      if (entry.holeSource !== nextHoleSource) {
        dispatchHoles(entry.holeSource, []);
      }
    }
  };

  entry.dialog.addEventListener("transitionend", onTransitionEnd);
  fallbackTimer = setTimeout(() => finalize(true), Math.ceil(durationMs) + 60);
}

export function syncPanelsState(state) {
  lastState = state;
  if (currentOverlay?.type === "settings") {
    renderSettingsBody(currentOverlay.body, state);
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
  if (!root) return null;

  const holeSource = type === "palette" ? "palette" : "overlay";
  let prevFocus = null;

  if (currentOverlay) {
    prevFocus = currentOverlay.returnFocusEl;
    const prevSource = currentOverlay.holeSource;
    cleanupOverlayObservers(currentOverlay);
    currentOverlay = null;
    if (prevSource !== holeSource) {
      dispatchHoles(prevSource, []);
    }
  } else if (closingOverlay) {
    prevFocus = closingOverlay.entry.returnFocusEl;
    closingOverlay.cancel(holeSource);
  } else {
    prevFocus = document.activeElement && document.activeElement !== document.body ? document.activeElement : null;
  }

  const seq = ++overlaySeq;

  root.textContent = "";
  root.hidden = false;

  dialogEl.classList.add("overlay-dialog");

  const backdrop = document.createElement("div");
  backdrop.className = type === "palette" ? "overlay-backdrop overlay-palette" : "overlay-backdrop";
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

  const entry = {
    seq,
    type,
    holeSource,
    backdrop,
    dialog: dialogEl,
    returnFocusEl: prevFocus,
    closing: false,
    lastHoleKey: "",
    openRaf: 0,
    holeRaf: 0,
    resizeObserver: null,
    onWindowResize: null
  };

  const syncHole = () => {
    if (overlaySeq !== seq || entry.closing) return;
    const rect = computeHoleRect(dialogEl, HOLE_SHADOW_PAD);
    if (!rect) return;
    const key = `${rect.x},${rect.y},${rect.width},${rect.height},${rect.radius}`;
    if (key === entry.lastHoleKey) return;
    entry.lastHoleKey = key;
    dispatchHoles(holeSource, [rect]);
  };

  const scheduleHoleSync = () => {
    if (entry.holeRaf || overlaySeq !== seq || entry.closing) return;
    entry.holeRaf = requestAnimationFrame(() => {
      entry.holeRaf = 0;
      syncHole();
    });
  };

  if (typeof ResizeObserver === "function") {
    entry.resizeObserver = new ResizeObserver(scheduleHoleSync);
    entry.resizeObserver.observe(dialogEl);
  }
  entry.onWindowResize = scheduleHoleSync;
  window.addEventListener("resize", entry.onWindowResize);

  const noMotion =
    document.body.classList.contains("battery-saver") ||
    Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);

  if (noMotion) {
    syncHole();
    backdrop.classList.add("is-open");
  } else {
    entry.openRaf = requestAnimationFrame(() => {
      entry.openRaf = 0;
      if (overlaySeq !== seq || entry.closing) return;
      syncHole();
      void dialogEl.offsetWidth;
      backdrop.classList.add("is-open");
    });
  }

  currentOverlay = entry;
  return entry;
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

      if (item.kind === "tab") {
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
        sc.textContent = item.shortcut;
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

  input.addEventListener("input", () => {
    selectedIndex = 0;
    renderList();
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
    "Allow local CLI agents to connect via authenticated Windows named pipe.",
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
    ["auto", "Auto (follow Windows)"],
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
    "Disable UI motion transitions while Windows battery saver is active.",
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
  desc.textContent = "CSS files in %APPDATA%\\Inertial\\mods\\ apply live to the browser chrome.";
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
  { name: "Andromeda", theme: { accent: "#8ea2ff", gradient: ["#16205a", "#24185a", "#3a1c6b"], grain: 0.2, mode: "dark" } },
  { name: "Aurora", theme: { accent: "#5eead4", gradient: ["#0c3a44", "#0f2f52", "#1c4a3a"], grain: 0.2, mode: "dark" } },
  { name: "Orion", theme: { accent: "#ff8fb1", gradient: ["#4a1438", "#2a1550", "#5a1a2e"], grain: 0.2, mode: "dark" } },
  { name: "Nova", theme: { accent: "#ffb86b", gradient: ["#4a2a10", "#3a1830", "#552414"], grain: 0.2, mode: "dark" } },
  { name: "Nebula", theme: { accent: "#e39bff", gradient: ["#3a1458", "#141e5c", "#5a1a5a"], grain: 0.2, mode: "dark" } },
  { name: "Comet", theme: { accent: "#7dd3fc", gradient: ["#0d2c55", "#102a4a", "#123a5c"], grain: 0.2, mode: "dark" } },
  { name: "Pulsar", theme: { accent: "#a3e635", gradient: ["#1c3a12", "#0f2e3a", "#23381a"], grain: 0.2, mode: "dark" } },
  { name: "Eclipse", theme: { accent: "#c7d2fe", gradient: ["#121a3c", "#0c1230"], grain: 0.2, mode: "dark" } }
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
