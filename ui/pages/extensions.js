import { applyTheme, createFaviconEl, inertial, request } from "./common.js";

const countEl = document.getElementById("ext-count");
const listEl = document.getElementById("ext-list");
const emptyEl = document.getElementById("ext-empty");
const loadBtn = document.getElementById("btn-load-unpacked");
const importBtn = document.getElementById("btn-import-chrome");

let extensions = [];

function normalizeList(data) {
  if (Array.isArray(data)) return data;
  if (data && Array.isArray(data.extensions)) return data.extensions;
  return [];
}

function render(items) {
  const active = document.activeElement;
  const focusedId = active && listEl.contains(active) ? active.dataset.extId || null : null;
  const focusedAction = focusedId ? active.dataset.extAction || null : null;

  extensions = normalizeList(items);
  countEl.textContent = `${extensions.length} installed`;
  listEl.textContent = "";

  if (extensions.length === 0) {
    listEl.hidden = true;
    emptyEl.hidden = false;
    return;
  }

  emptyEl.hidden = true;
  listEl.hidden = false;

  let refocusEl = null;

  for (const ext of extensions) {
    if (!ext || !ext.id) continue;
    const enabled = Boolean(ext.enabled);

    const row = document.createElement("article");
    row.className = enabled ? "ext-row" : "ext-row disabled";

    row.appendChild(createFaviconEl(ext.icon, ext.name || ext.id, "", "lg"));

    const info = document.createElement("div");
    info.className = "ext-info";

    const titleRow = document.createElement("div");
    titleRow.className = "ext-title-row";

    const nameEl = document.createElement("span");
    nameEl.className = "ext-name";
    nameEl.textContent = ext.name || ext.id;
    titleRow.appendChild(nameEl);

    if (ext.version) {
      const verEl = document.createElement("span");
      verEl.className = "ext-version";
      verEl.textContent = String(ext.version);
      titleRow.appendChild(verEl);
    }

    info.appendChild(titleRow);

    if (ext.path) {
      const pathEl = document.createElement("div");
      pathEl.className = "ext-path";
      pathEl.textContent = String(ext.path);
      pathEl.title = String(ext.path);
      info.appendChild(pathEl);
    }

    row.appendChild(info);

    const controls = document.createElement("div");
    controls.className = "ext-controls";

    const toggleBtn = document.createElement("button");
    toggleBtn.type = "button";
    toggleBtn.className = enabled ? "switch on" : "switch";
    toggleBtn.dataset.extId = ext.id;
    toggleBtn.dataset.extAction = "toggle";
    toggleBtn.setAttribute("role", "switch");
    toggleBtn.setAttribute("aria-checked", String(enabled));
    toggleBtn.setAttribute("aria-label", `${enabled ? "Disable" : "Enable"} ${ext.name || ext.id}`);

    const thumb = document.createElement("span");
    thumb.className = "switch-thumb";
    toggleBtn.appendChild(thumb);

    toggleBtn.addEventListener("click", () => {
      const next = !Boolean(ext.enabled);
      ext.enabled = next;
      render(extensions);
      inertial.send({ cmd: "extensions.toggle", id: ext.id, enabled: next });
    });

    const removeBtn = document.createElement("button");
    removeBtn.type = "button";
    removeBtn.className = "btn btn-danger";
    removeBtn.dataset.extId = ext.id;
    removeBtn.dataset.extAction = "remove";
    removeBtn.textContent = "Remove";
    removeBtn.addEventListener("click", () => {
      inertial.send({ cmd: "extensions.remove", id: ext.id });
    });

    if (focusedId && ext.id === focusedId) {
      if (focusedAction === "toggle") refocusEl = toggleBtn;
      else if (focusedAction === "remove") refocusEl = removeBtn;
    }

    controls.appendChild(toggleBtn);
    controls.appendChild(removeBtn);
    row.appendChild(controls);

    listEl.appendChild(row);
  }

  if (refocusEl) {
    refocusEl.focus({ preventScroll: true });
  }
}

loadBtn.addEventListener("click", () => {
  inertial.send({ cmd: "extensions.loadUnpacked" });
});

importBtn.addEventListener("click", () => {
  inertial.send({ cmd: "extensions.import" });
});

if (typeof inertial.on === "function") {
  inertial.on("state", (state) => {
    applyTheme(state);
  });
  inertial.on("extensions", (data) => {
    render(data);
  });
}

request("extensions.list", {}, "extensions").then((data) => {
  render(data);
});
