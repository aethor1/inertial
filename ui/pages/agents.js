import { applyTheme, inertial, request } from "./common.js";

const statusPill = document.getElementById("agent-status-pill");
const pipeEl = document.getElementById("agent-pipe");
const toggleLabel = document.getElementById("agent-toggle-label");
const toggleBtn = document.getElementById("agent-toggle");
const windowsCount = document.getElementById("windows-count");
const windowsList = document.getElementById("windows-list");
const windowsEmpty = document.getElementById("windows-empty");
const commandsCount = document.getElementById("commands-count");
const commandsList = document.getElementById("commands-list");
const commandsEmpty = document.getElementById("commands-empty");

let enabled = false;
let pipeName = "";
let windows = [];
let commands = [];

function toTimestampMs(ts) {
  if (typeof ts === "number" && Number.isFinite(ts)) {
    return ts < 1e12 ? ts * 1000 : ts;
  }
  if (typeof ts === "string" && ts.trim()) {
    const num = Number(ts);
    if (Number.isFinite(num)) return num < 1e12 ? num * 1000 : num;
    const parsed = Date.parse(ts);
    if (!Number.isNaN(parsed)) return parsed;
  }
  return 0;
}

function formatTime(ts) {
  const ms = toTimestampMs(ts);
  if (!ms) return typeof ts === "string" && ts.trim() ? ts.trim() : "--:--:--";
  const d = new Date(ms);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${mm}:${ss}`;
}

function renderStatus() {
  statusPill.textContent = enabled ? "Active" : "Off";
  statusPill.className = enabled ? "pill pill-ok" : "pill";
  toggleLabel.textContent = enabled ? "Enabled" : "Disabled";
  toggleBtn.classList.toggle("on", enabled);
  toggleBtn.setAttribute("aria-checked", String(enabled));
  pipeEl.textContent = enabled ? pipeName || "Listening..." : "Not active";
}

function renderWindows() {
  windowsCount.textContent = String(windows.length);
  windowsList.textContent = "";

  if (windows.length === 0) {
    windowsList.hidden = true;
    windowsEmpty.hidden = false;
    return;
  }

  windowsEmpty.hidden = true;
  windowsList.hidden = false;

  for (const win of windows) {
    if (!win) continue;
    const row = document.createElement("div");
    row.className = "window-row";

    const meta = document.createElement("div");
    meta.className = "window-meta";

    const title = document.createElement("div");
    title.className = "window-title";
    title.textContent = win.title || win.url || "Agent Tab";

    const url = document.createElement("div");
    url.className = "window-url";
    url.textContent = win.url || "";

    meta.appendChild(title);
    meta.appendChild(url);
    row.appendChild(meta);

    if (win.tabId) {
      const idPill = document.createElement("span");
      idPill.className = "pill mono";
      idPill.textContent = String(win.tabId);
      row.appendChild(idPill);
    }

    windowsList.appendChild(row);
  }
}

function renderCommands() {
  const sorted = commands
    .map((item, idx) => ({ item, idx, ms: toTimestampMs(item && item.ts) }))
    .filter((entry) => entry.item && typeof entry.item === "object")
    .sort((a, b) => (b.ms - a.ms) || (b.idx - a.idx))
    .slice(0, 50);

  commandsCount.textContent = String(sorted.length);
  commandsList.textContent = "";

  if (sorted.length === 0) {
    commandsList.hidden = true;
    commandsEmpty.hidden = false;
    return;
  }

  commandsEmpty.hidden = true;
  commandsList.hidden = false;

  for (const { item } of sorted) {
    const row = document.createElement("div");
    row.className = "cmd-row";

    const tsEl = document.createElement("span");
    tsEl.className = "cmd-ts";
    tsEl.textContent = formatTime(item.ts);

    const cmdEl = document.createElement("span");
    cmdEl.className = "cmd-text";
    cmdEl.textContent = String(item.cmd || "");
    cmdEl.title = String(item.cmd || "");

    const tags = document.createElement("span");
    tags.className = "cmd-tags";

    if (item.tab) {
      const tabPill = document.createElement("span");
      tabPill.className = "pill mono";
      tabPill.textContent = String(item.tab);
      tags.appendChild(tabPill);
    }

    if (typeof item.ok === "boolean") {
      const okPill = document.createElement("span");
      okPill.className = item.ok ? "pill pill-ok" : "pill pill-danger";
      okPill.textContent = item.ok ? "ok" : "err";
      tags.appendChild(okPill);
    }

    row.appendChild(tsEl);
    row.appendChild(cmdEl);
    row.appendChild(tags);
    commandsList.appendChild(row);
  }
}

function renderAll() {
  renderStatus();
  renderWindows();
  renderCommands();
}

function applyAgentPayload(data) {
  if (!data || typeof data !== "object") {
    renderAll();
    return;
  }
  if (typeof data.enabled === "boolean") {
    enabled = data.enabled;
  }
  pipeName = typeof data.pipe === "string" ? data.pipe : "";
  windows = Array.isArray(data.windows) ? data.windows : [];
  commands = Array.isArray(data.commands) ? data.commands : [];
  renderAll();
}

toggleBtn.addEventListener("click", () => {
  const next = !enabled;
  enabled = next;
  if (!next) pipeName = "";
  renderStatus();
  inertial.send({ cmd: "agent.toggle", enabled: next });
});

if (typeof inertial.on === "function") {
  inertial.on("state", (state) => {
    if (!state || typeof state !== "object") return;
    applyTheme(state);
    if (typeof state.agentEnabled === "boolean") {
      enabled = state.agentEnabled;
      renderStatus();
    }
  });
  inertial.on("agent", (data) => {
    applyAgentPayload(data);
  });
}

request("agent.status", {}, "agent").then((data) => {
  applyAgentPayload(data);
});
