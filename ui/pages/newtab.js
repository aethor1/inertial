import { applyTheme, createFaviconEl, formatHost, inertial } from "./common.js";

const wsBadge = document.getElementById("ws-badge");
const wsName = document.getElementById("ws-name");
const searchForm = document.getElementById("search-form");
const searchInput = document.getElementById("search-input");
const essentialsSection = document.getElementById("essentials-section");
const essentialsGrid = document.getElementById("essentials-grid");
const recentSection = document.getElementById("recent-section");
const recentList = document.getElementById("recent-list");

let currentState = null;

function resolveTarget(raw) {
  const q = String(raw || "").trim();
  if (!q) return "";
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(q) || /^(about|inertial|file):/i.test(q)) {
    return q;
  }
  if (!/\s/.test(q)) {
    if (/^(localhost|\d{1,3}(\.\d{1,3}){3}|\[[0-9a-f:]+\])(:\d+)?([/?#].*)?$/i.test(q)) {
      return "http://" + q;
    }
    if (/^([a-z0-9-]+\.)+[a-z][a-z0-9-]*[a-z](:\d+)?([/?#].*)?$/i.test(q)) {
      return "https://" + q;
    }
  }
  return "https://www.google.com/search?q=" + encodeURIComponent(q);
}

function renderWorkspace(state) {
  const ws = Array.isArray(state.workspaces)
    ? state.workspaces.find((w) => w.id === state.activeWorkspace) || state.workspaces[0]
    : null;
  if (ws && ws.name) {
    wsName.textContent = ws.name;
    wsBadge.hidden = false;
  } else {
    wsBadge.hidden = true;
  }
}

function renderEssentials(state) {
  const items = Array.isArray(state.essentials) ? state.essentials : [];
  essentialsGrid.textContent = "";
  essentialsSection.hidden = items.length === 0;
  for (const ess of items) {
    if (!ess || !ess.url) continue;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "essential-card";
    btn.title = ess.title || ess.url;
    btn.appendChild(createFaviconEl(ess.favicon, ess.title, ess.url, "lg"));
    const label = document.createElement("span");
    label.className = "essential-title";
    label.textContent = ess.title || formatHost(ess.url) || ess.url;
    btn.appendChild(label);
    btn.addEventListener("click", () => {
      inertial.send({
        cmd: "tab.new",
        url: ess.url,
        workspace: state.activeWorkspace
      });
    });
    essentialsGrid.appendChild(btn);
  }
}

function renderRecent(state) {
  const tabs = Array.isArray(state.tabs) ? state.tabs : [];
  const recent = tabs
    .filter((t) => t && t.workspace === state.activeWorkspace && t.id !== state.activeTab)
    .sort((a, b) => (Number(b.lastActive) || 0) - (Number(a.lastActive) || 0))
    .slice(0, 8);

  recentList.textContent = "";
  recentSection.hidden = recent.length === 0;

  for (const tab of recent) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "recent-item";
    btn.title = tab.title || tab.url || "";
    btn.appendChild(createFaviconEl(tab.favicon, tab.title, tab.url));

    const meta = document.createElement("span");
    meta.className = "recent-meta";

    const title = document.createElement("span");
    title.className = "recent-title";
    title.textContent = tab.title || tab.url || "Untitled";

    const host = document.createElement("span");
    host.className = "recent-host";
    host.textContent = formatHost(tab.url);

    meta.appendChild(title);
    meta.appendChild(host);
    btn.appendChild(meta);

    btn.addEventListener("click", () => {
      inertial.send({ cmd: "tab.activate", id: tab.id });
    });

    recentList.appendChild(btn);
  }
}

searchForm.addEventListener("submit", (ev) => {
  ev.preventDefault();
  const url = resolveTarget(searchInput.value);
  if (!url) return;
  const id = currentState ? currentState.activeTab : null;
  if (id == null) {
    inertial.send({ cmd: "tab.new", url });
  } else {
    inertial.send({ cmd: "nav.go", id, url });
  }
});

if (typeof inertial.on === "function") {
  inertial.on("state", (state) => {
    if (!state || typeof state !== "object") return;
    currentState = state;
    applyTheme(state);
    renderWorkspace(state);
    renderEssentials(state);
    renderRecent(state);
  });
}

searchInput.focus();
