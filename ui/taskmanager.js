const MAX_SAMPLES = 60;
const SPARK_W = 84;
const SPARK_H = 22;

const KIND_LABELS = {
  browser: "Browser",
  gpu: "GPU",
  ui: "UI",
  tab: "Tab",
  extension: "Extension",
  utility: "Utility",
  network: "Network"
};

const SLEEP_LABELS = {
  live: "Live",
  throttled: "Throttled",
  frozen: "Frozen",
  discarded: "Discarded"
};

const SLEEP_RANK = {
  live: 4,
  throttled: 3,
  frozen: 2,
  discarded: 1
};

const TEXT_SORT_COLS = new Set(["name", "kind"]);

const tbody = document.getElementById("task-body");
const emptyState = document.getElementById("empty-state");
const procCountEl = document.getElementById("proc-count");
const powerPillEl = document.getElementById("power-pill");
const filterInput = document.getElementById("filter-input");
const filterClear = document.getElementById("filter-clear");

const sumCpuEl = document.getElementById("sum-cpu");
const sumProcsEl = document.getElementById("sum-procs");
const sumWsEl = document.getElementById("sum-ws");
const sumPrivEl = document.getElementById("sum-priv");
const sumGpuMemEl = document.getElementById("sum-gpu-mem");
const sumGpuEngEl = document.getElementById("sum-gpu-eng");
const sumIoEl = document.getElementById("sum-io");
const sumNetEl = document.getElementById("sum-net");

const totNameEl = document.getElementById("tot-name");
const totCpuEl = document.getElementById("tot-cpu");
const totWsEl = document.getElementById("tot-ws");
const totPrivEl = document.getElementById("tot-priv");
const totGpuDedEl = document.getElementById("tot-gpu-ded");
const totGpuShEl = document.getElementById("tot-gpu-sh");
const totGpuEngEl = document.getElementById("tot-gpu-eng");
const totIoEl = document.getElementById("tot-io");
const totNetEl = document.getElementById("tot-net");
const totSparkCanvas = document.getElementById("tot-spark");

const sortHeaders = Array.from(document.querySelectorAll("thead th[data-col]"));
const sortButtons = Array.from(document.querySelectorAll("thead .sort-btn[data-sort]"));

const rowMap = new Map();
const cpuHistory = new Map();
const totalCpuHistory = [];
const modStyles = new Map();
const TOTAL_SPARK_KEY = "__total__";
const dirtySparklines = new Set();

let sortCol = "cpu";
let sortDir = "desc";
let filterText = "";
let lastSnapshot = null;
let sparkRaf = 0;
let activeRowPid = null;

function bridge() {
  return window.inertial || null;
}

function send(msg) {
  const b = bridge();
  if (b && typeof b.send === "function") {
    b.send(msg);
  }
}

function num(v) {
  const n = Number(v);
  return Number.isFinite(n) ? n : 0;
}

function formatPct(v) {
  return `${num(v).toFixed(1)}%`;
}

function formatBytes(v) {
  const n = Math.max(0, num(v));
  if (n < 1024) return `${Math.round(n)} B`;
  if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1073741824) return `${(n / 1048576).toFixed(1)} MB`;
  if (n < 1099511627776) return `${(n / 1073741824).toFixed(2)} GB`;
  return `${(n / 1099511627776).toFixed(2)} TB`;
}

function formatRate(v) {
  return `${formatBytes(v)}/s`;
}

function formatUptime(sec) {
  const total = Math.max(0, Math.floor(num(sec)));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}h ${m}m ${s}s`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

function setText(el, text) {
  if (el.textContent !== text) {
    el.textContent = text;
  }
}

function setAttr(el, name, value) {
  if (value == null || value === "") {
    if (el.hasAttribute(name)) el.removeAttribute(name);
  } else if (el.getAttribute(name) !== value) {
    el.setAttribute(name, value);
  }
}

function accentColor() {
  return getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#6d8cff";
}

function drawSparkline(canvas, samples, color, dpr) {
  if (!canvas) return;
  const scale = dpr || Math.max(1, window.devicePixelRatio || 1);
  const strokeColor = color || accentColor();
  const targetW = Math.round(SPARK_W * scale);
  const targetH = Math.round(SPARK_H * scale);
  if (canvas.width !== targetW || canvas.height !== targetH) {
    canvas.width = targetW;
    canvas.height = targetH;
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  ctx.clearRect(0, 0, SPARK_W, SPARK_H);

  const count = samples.length;
  if (count === 0) return;

  let peak = 0;
  for (let i = 0; i < count; i++) {
    if (samples[i] > peak) peak = samples[i];
  }
  const ceiling = Math.max(25, peak * 1.15);
  const padY = 2;
  const plotH = SPARK_H - padY * 2;
  const stepX = SPARK_W / (MAX_SAMPLES - 1);
  const startSlot = MAX_SAMPLES - count;

  const points = [];
  for (let i = 0; i < count; i++) {
    const x = (startSlot + i) * stepX;
    const ratio = Math.min(1, Math.max(0, samples[i] / ceiling));
    const y = SPARK_H - padY - ratio * plotH;
    points.push([x, y]);
  }

  ctx.save();
  if (points.length === 1) {
    const [px, py] = points[0];
    ctx.fillStyle = strokeColor;
    ctx.beginPath();
    ctx.arc(px - 1, py, 1.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
    return;
  }

  ctx.beginPath();
  ctx.moveTo(points[0][0], SPARK_H - 0.5);
  for (let i = 0; i < points.length; i++) {
    ctx.lineTo(points[i][0], points[i][1]);
  }
  ctx.lineTo(points[points.length - 1][0], SPARK_H - 0.5);
  ctx.closePath();
  ctx.globalAlpha = 0.16;
  ctx.fillStyle = strokeColor;
  ctx.fill();

  ctx.beginPath();
  ctx.moveTo(points[0][0], points[0][1]);
  for (let i = 1; i < points.length; i++) {
    ctx.lineTo(points[i][0], points[i][1]);
  }
  ctx.globalAlpha = 0.95;
  ctx.strokeStyle = strokeColor;
  ctx.lineWidth = 1.4;
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  ctx.stroke();
  ctx.restore();

  const latest = samples[count - 1];
  setAttr(canvas, "title", `60s CPU — now ${formatPct(latest)}, peak ${formatPct(peak)}`);
}

function flushSparklines() {
  sparkRaf = 0;
  if (dirtySparklines.size === 0) return;
  const color = accentColor();
  const dpr = Math.max(1, window.devicePixelRatio || 1);
  for (const key of dirtySparklines) {
    if (key === TOTAL_SPARK_KEY) {
      if (totSparkCanvas && totSparkCanvas.isConnected) {
        drawSparkline(totSparkCanvas, totalCpuHistory, color, dpr);
      }
    } else {
      const entry = rowMap.get(key);
      if (entry && entry.canvas.isConnected) {
        drawSparkline(entry.canvas, cpuHistory.get(key) || [], color, dpr);
      }
    }
  }
  dirtySparklines.clear();
}

function scheduleSparkDraw() {
  if (sparkRaf || dirtySparklines.size === 0) return;
  sparkRaf = requestAnimationFrame(flushSparklines);
}

function createRowEntry(pid) {
  const tr = document.createElement("tr");
  tr.dataset.pid = String(pid);
  tr.tabIndex = -1;

  const tdName = document.createElement("td");
  tdName.className = "col-name sticky-col";
  const nameSpan = document.createElement("span");
  nameSpan.className = "name-text";
  tdName.appendChild(nameSpan);

  const tdKind = document.createElement("td");
  tdKind.className = "col-kind";
  const kindSpan = document.createElement("span");
  kindSpan.className = "kind-badge";
  tdKind.appendChild(kindSpan);

  const tdSleep = document.createElement("td");
  tdSleep.className = "col-sleep";
  const sleepSpan = document.createElement("span");
  tdSleep.appendChild(sleepSpan);

  const tdCpu = document.createElement("td");
  tdCpu.className = "col-num num";

  const tdWs = document.createElement("td");
  tdWs.className = "col-num num";

  const tdPriv = document.createElement("td");
  tdPriv.className = "col-num num";

  const tdGpuDed = document.createElement("td");
  tdGpuDed.className = "col-num num";

  const tdGpuSh = document.createElement("td");
  tdGpuSh.className = "col-num num";

  const tdGpuEng = document.createElement("td");
  tdGpuEng.className = "col-num num";

  const tdIo = document.createElement("td");
  tdIo.className = "col-num num";

  const tdNet = document.createElement("td");
  tdNet.className = "col-num num";

  const tdPid = document.createElement("td");
  tdPid.className = "col-num mono";

  const tdUptime = document.createElement("td");
  tdUptime.className = "col-num num";

  const tdSpark = document.createElement("td");
  tdSpark.className = "col-spark";
  const canvas = document.createElement("canvas");
  canvas.className = "sparkline";
  canvas.width = SPARK_W;
  canvas.height = SPARK_H;
  tdSpark.appendChild(canvas);

  const tdActions = document.createElement("td");
  tdActions.className = "col-actions";
  const actionGroup = document.createElement("div");
  actionGroup.className = "action-group";

  const btnSleep = document.createElement("button");
  btnSleep.type = "button";
  btnSleep.className = "action-btn action-sleep";
  btnSleep.textContent = "Sleep";

  const btnWake = document.createElement("button");
  btnWake.type = "button";
  btnWake.className = "action-btn action-wake";
  btnWake.textContent = "Wake";

  const btnKill = document.createElement("button");
  btnKill.type = "button";
  btnKill.className = "action-btn action-kill";
  btnKill.textContent = "End";

  actionGroup.append(btnSleep, btnWake, btnKill);
  tdActions.appendChild(actionGroup);

  tr.append(
    tdName,
    tdKind,
    tdSleep,
    tdCpu,
    tdWs,
    tdPriv,
    tdGpuDed,
    tdGpuSh,
    tdGpuEng,
    tdIo,
    tdNet,
    tdPid,
    tdUptime,
    tdSpark,
    tdActions
  );

  const entry = {
    pid,
    tr,
    nameSpan,
    kindSpan,
    sleepSpan,
    tdCpu,
    tdWs,
    tdPriv,
    tdGpuDed,
    tdGpuSh,
    tdGpuEng,
    tdIo,
    tdNet,
    tdPid,
    tdUptime,
    canvas,
    btnSleep,
    btnWake,
    btnKill,
    row: null
  };

  btnSleep.addEventListener("click", () => {
    if (entry.row && entry.row.tabId != null) {
      send({ cmd: "tab.sleep", id: entry.row.tabId });
    }
  });

  btnWake.addEventListener("click", () => {
    if (entry.row && entry.row.tabId != null) {
      send({ cmd: "tab.wake", id: entry.row.tabId });
    }
  });

  btnKill.addEventListener("click", () => {
    const kind = entry.row ? entry.row.kind : "";
    if (!killable(kind)) return;
    if (kind !== "tab" && !btnKill.classList.contains("armed")) {
      btnKill.classList.add("armed");
      btnKill.textContent = "Confirm";
      return;
    }
    disarmKill(btnKill);
    send({ cmd: "taskmgr.kill", pid: entry.pid });
  });

  btnKill.addEventListener("blur", () => disarmKill(btnKill));

  return entry;
}

function killable(kind) {
  return kind !== "browser" && kind !== "ui";
}

function disarmKill(btn) {
  if (!btn.classList.contains("armed")) return;
  btn.classList.remove("armed");
  btn.textContent = "End";
}

function updateRowEntry(entry, row) {
  entry.row = row;

  const displayName = row.name || `Process ${row.pid}`;
  setText(entry.nameSpan, displayName);
  setAttr(entry.nameSpan, "title", displayName);

  const kindKey = String(row.kind || "utility");
  setText(entry.kindSpan, KIND_LABELS[kindKey] || kindKey);

  const sleepKey = row.sleep && SLEEP_LABELS[row.sleep] ? row.sleep : null;
  if (sleepKey) {
    setText(entry.sleepSpan, SLEEP_LABELS[sleepKey]);
    const sleepClass = `sleep-badge sleep-${sleepKey}`;
    if (entry.sleepSpan.className !== sleepClass) {
      entry.sleepSpan.className = sleepClass;
    }
  } else {
    setText(entry.sleepSpan, "—");
    if (entry.sleepSpan.className !== "muted") {
      entry.sleepSpan.className = "muted";
    }
  }

  const cpuVal = num(row.cpu);
  setText(entry.tdCpu, formatPct(cpuVal));
  const cpuClass = cpuVal >= 50 ? "col-num num level-high" : cpuVal >= 20 ? "col-num num level-warn" : "col-num num";
  if (entry.tdCpu.className !== cpuClass) {
    entry.tdCpu.className = cpuClass;
  }

  setText(entry.tdWs, formatBytes(row.workingSet));
  setText(entry.tdPriv, formatBytes(row.privateBytes));
  setText(entry.tdGpuDed, formatBytes(row.gpuDedicated));
  setText(entry.tdGpuSh, formatBytes(row.gpuShared));

  const gpuEngVal = num(row.gpuEngine);
  setText(entry.tdGpuEng, formatPct(gpuEngVal));
  const gpuClass = gpuEngVal >= 50 ? "col-num num level-high" : gpuEngVal >= 20 ? "col-num num level-warn" : "col-num num";
  if (entry.tdGpuEng.className !== gpuClass) {
    entry.tdGpuEng.className = gpuClass;
  }

  const ioRead = num(row.ioRead);
  const ioWrite = num(row.ioWrite);
  setText(entry.tdIo, formatRate(ioRead + ioWrite));
  setAttr(entry.tdIo, "title", `Read: ${formatRate(ioRead)} · Write: ${formatRate(ioWrite)}`);

  const hasNet = row.netRx !== undefined || row.netTx !== undefined;
  if (hasNet) {
    const rx = num(row.netRx);
    const tx = num(row.netTx);
    setText(entry.tdNet, formatRate(rx + tx));
    setAttr(entry.tdNet, "title", `Rx: ${formatRate(rx)} · Tx: ${formatRate(tx)}`);
    if (entry.tdNet.className !== "col-num num") {
      entry.tdNet.className = "col-num num";
    }
  } else {
    setText(entry.tdNet, "—");
    setAttr(entry.tdNet, "title", null);
    if (entry.tdNet.className !== "col-num num muted") {
      entry.tdNet.className = "col-num num muted";
    }
  }

  setText(entry.tdPid, String(row.pid));
  setText(entry.tdUptime, formatUptime(row.uptimeSec));

  setAttr(entry.canvas, "aria-label", `CPU usage last 60 seconds for ${displayName}`);
  dirtySparklines.add(entry.pid);

  const isTabWithId = row.kind === "tab" && row.tabId !== undefined && row.tabId !== null && row.tabId !== "";
  entry.btnSleep.hidden = !isTabWithId;
  entry.btnWake.hidden = !isTabWithId;
  if (isTabWithId) {
    entry.btnSleep.disabled = row.sleep === "discarded";
    entry.btnWake.disabled = row.sleep === "live";
    setAttr(entry.btnSleep, "aria-label", `Sleep tab ${displayName}`);
    setAttr(entry.btnSleep, "title", row.sleep === "discarded" ? "Tab is already discarded" : "Sleep tab");
    setAttr(entry.btnWake, "aria-label", `Wake tab ${displayName}`);
    setAttr(entry.btnWake, "title", row.sleep === "live" ? "Tab is already awake" : "Wake tab");
  }

  const canKill = killable(row.kind);
  entry.btnKill.disabled = !canKill;
  if (!canKill) disarmKill(entry.btnKill);
  setAttr(entry.btnKill, "aria-label", canKill ? `End process ${displayName} (PID ${row.pid})` : `${displayName} cannot be ended`);
  setAttr(entry.btnKill, "title", canKill ? (row.kind === "tab" ? `End process (PID ${row.pid})` : `End process (PID ${row.pid}), click twice to confirm`) : "Ending this process would close Inertial");
}

function sortValue(row, col) {
  switch (col) {
    case "name":
      return String(row.name || "").toLowerCase();
    case "kind":
      return String(row.kind || "").toLowerCase();
    case "sleep":
      return SLEEP_RANK[row.sleep] || 0;
    case "cpu":
      return num(row.cpu);
    case "workingSet":
      return num(row.workingSet);
    case "privateBytes":
      return num(row.privateBytes);
    case "gpuDedicated":
      return num(row.gpuDedicated);
    case "gpuShared":
      return num(row.gpuShared);
    case "gpuEngine":
      return num(row.gpuEngine);
    case "diskIo":
      return num(row.ioRead) + num(row.ioWrite);
    case "network":
      return row.netRx === undefined && row.netTx === undefined ? -1 : num(row.netRx) + num(row.netTx);
    case "pid":
      return num(row.pid);
    case "uptimeSec":
      return num(row.uptimeSec);
    default:
      return num(row.cpu);
  }
}

function compareRows(a, b) {
  const va = sortValue(a, sortCol);
  const vb = sortValue(b, sortCol);
  let cmp = 0;
  if (typeof va === "string" && typeof vb === "string") {
    cmp = va.localeCompare(vb, undefined, { numeric: true, sensitivity: "base" });
  } else {
    cmp = va - vb;
  }
  if (cmp === 0) {
    return num(a.pid) - num(b.pid);
  }
  return sortDir === "asc" ? cmp : -cmp;
}

function matchesFilter(row, query) {
  if (!query) return true;
  const name = String(row.name || "").toLowerCase();
  const kind = String(row.kind || "").toLowerCase();
  const pid = String(row.pid);
  const sleep = String(row.sleep || "").toLowerCase();
  return name.includes(query) || kind.includes(query) || pid.includes(query) || sleep.includes(query);
}

function updateSortIndicators() {
  for (const th of sortHeaders) {
    const col = th.dataset.col;
    const arrow = th.querySelector(".sort-arrow");
    if (col === sortCol) {
      th.setAttribute("aria-sort", sortDir === "asc" ? "ascending" : "descending");
      if (arrow) setText(arrow, sortDir === "asc" ? "▲" : "▼");
    } else {
      th.setAttribute("aria-sort", "none");
      if (arrow) setText(arrow, "");
    }
  }
}

function computeFallbackTotals(rows) {
  let cpu = 0;
  let workingSet = 0;
  let privateBytes = 0;
  let gpuDedicated = 0;
  let gpuShared = 0;
  let gpuEngine = 0;
  let ioRead = 0;
  let ioWrite = 0;
  let netRx = 0;
  let netTx = 0;
  let hasNet = false;
  for (const r of rows) {
    cpu += num(r.cpu);
    workingSet += num(r.workingSet);
    privateBytes += num(r.privateBytes);
    gpuDedicated += num(r.gpuDedicated);
    gpuShared += num(r.gpuShared);
    gpuEngine += num(r.gpuEngine);
    ioRead += num(r.ioRead);
    ioWrite += num(r.ioWrite);
    if (r.netRx !== undefined || r.netTx !== undefined) {
      hasNet = true;
      netRx += num(r.netRx);
      netTx += num(r.netTx);
    }
  }
  const out = { cpu, workingSet, privateBytes, gpuDedicated, gpuShared, gpuEngine, ioRead, ioWrite };
  if (hasNet) {
    out.netRx = netRx;
    out.netTx = netTx;
  }
  return out;
}

function renderTotals(totals, totalCount, visibleCount) {
  const t = totals || {};
  const ioRead = num(t.ioRead);
  const ioWrite = num(t.ioWrite);
  const ioTotal = ioRead + ioWrite;
  const hasNet = t.netRx !== undefined || t.netTx !== undefined;
  const netRx = num(t.netRx);
  const netTx = num(t.netTx);
  const netTotal = netRx + netTx;

  const countLabel = filterText
    ? `${visibleCount} of ${totalCount} processes`
    : `${totalCount} ${totalCount === 1 ? "process" : "processes"}`;
  setText(procCountEl, countLabel);
  setText(totNameEl, `Totals (${totalCount})`);

  setText(totCpuEl, formatPct(t.cpu));
  setText(totWsEl, formatBytes(t.workingSet));
  setText(totPrivEl, formatBytes(t.privateBytes));
  setText(totGpuDedEl, formatBytes(t.gpuDedicated));
  setText(totGpuShEl, formatBytes(t.gpuShared));
  setText(totGpuEngEl, formatPct(t.gpuEngine));
  setText(totIoEl, formatRate(ioTotal));
  setAttr(totIoEl, "title", `Read: ${formatRate(ioRead)} · Write: ${formatRate(ioWrite)}`);

  if (hasNet) {
    setText(totNetEl, formatRate(netTotal));
    setAttr(totNetEl, "title", `Rx: ${formatRate(netRx)} · Tx: ${formatRate(netTx)}`);
    if (totNetEl.className !== "col-num num") {
      totNetEl.className = "col-num num";
    }
  } else {
    setText(totNetEl, "—");
    setAttr(totNetEl, "title", null);
    if (totNetEl.className !== "col-num num muted") {
      totNetEl.className = "col-num num muted";
    }
  }

  dirtySparklines.add(TOTAL_SPARK_KEY);

  setText(sumCpuEl, formatPct(t.cpu));
  setText(sumProcsEl, `${totalCount} ${totalCount === 1 ? "process" : "processes"}`);
  setText(sumWsEl, formatBytes(t.workingSet));
  setText(sumPrivEl, `Private ${formatBytes(t.privateBytes)}`);
  setText(sumGpuMemEl, formatBytes(num(t.gpuDedicated) + num(t.gpuShared)));
  setText(sumGpuEngEl, `Engine ${formatPct(t.gpuEngine)}`);
  setText(sumIoEl, formatRate(ioTotal));
  setText(sumNetEl, hasNet ? `Net ${formatRate(netTotal)}` : "Net —");
}

function syncRowTabIndex(targetPid) {
  const rows = tbody.children;
  if (rows.length === 0) {
    activeRowPid = null;
    return null;
  }
  let matched = null;
  if (targetPid !== null && targetPid !== undefined) {
    const wantPid = String(targetPid);
    for (let i = 0; i < rows.length; i++) {
      if (rows[i].dataset.pid === wantPid) {
        matched = rows[i];
        break;
      }
    }
  }
  if (!matched) {
    matched = rows[0];
  }
  activeRowPid = matched.dataset.pid;
  for (let i = 0; i < rows.length; i++) {
    const want = rows[i] === matched ? 0 : -1;
    if (rows[i].tabIndex !== want) {
      rows[i].tabIndex = want;
    }
  }
  return matched;
}

function captureRowFocus() {
  const active = document.activeElement;
  if (!active || !tbody.contains(active)) return null;
  const tr = active.closest("tr");
  if (!tr || tr.parentNode !== tbody) return null;
  const rows = tbody.children;
  let index = -1;
  for (let i = 0; i < rows.length; i++) {
    if (rows[i] === tr) {
      index = i;
      break;
    }
  }
  return {
    pid: tr.dataset.pid,
    index,
    el: active,
    isRow: active === tr
  };
}

function restoreRowFocus(focusState) {
  const rows = tbody.children;
  if (rows.length === 0) {
    activeRowPid = null;
    return;
  }
  if (!focusState) {
    syncRowTabIndex(activeRowPid);
    return;
  }
  let matched = null;
  for (let i = 0; i < rows.length; i++) {
    if (rows[i].dataset.pid === focusState.pid) {
      matched = rows[i];
      break;
    }
  }
  if (matched) {
    syncRowTabIndex(matched.dataset.pid);
    if (focusState.isRow) {
      if (document.activeElement !== matched) {
        matched.focus({ preventScroll: true });
      }
    } else if (focusState.el.isConnected && !focusState.el.hidden && !focusState.el.disabled) {
      if (document.activeElement !== focusState.el) {
        focusState.el.focus({ preventScroll: true });
      }
    } else if (document.activeElement !== matched) {
      matched.focus({ preventScroll: true });
    }
    return;
  }
  const fallbackIdx = Math.min(Math.max(0, focusState.index), rows.length - 1);
  const fallbackRow = rows[fallbackIdx];
  syncRowTabIndex(fallbackRow.dataset.pid);
  fallbackRow.focus({ preventScroll: true });
}

function renderView(savedFocus = null) {
  if (!lastSnapshot) {
    emptyState.hidden = false;
    setText(emptyState, "Waiting for process metrics…");
    return;
  }

  const focusState = savedFocus || captureRowFocus();
  const rows = Array.isArray(lastSnapshot.rows) ? lastSnapshot.rows : [];
  const totals = lastSnapshot.totals || computeFallbackTotals(rows);
  const query = filterText.trim().toLowerCase();

  const visible = rows.filter((r) => matchesFilter(r, query));
  visible.sort(compareRows);

  const visiblePids = new Set();
  for (const r of visible) {
    visiblePids.add(r.pid);
  }

  for (const [pid, entry] of rowMap.entries()) {
    if (!visiblePids.has(pid) && entry.tr.parentNode === tbody) {
      tbody.removeChild(entry.tr);
    }
  }

  for (let i = 0; i < visible.length; i++) {
    const row = visible[i];
    let entry = rowMap.get(row.pid);
    if (!entry) {
      entry = createRowEntry(row.pid);
      rowMap.set(row.pid, entry);
    }
    updateRowEntry(entry, row);

    const currentAtIndex = tbody.children[i];
    if (currentAtIndex !== entry.tr) {
      tbody.insertBefore(entry.tr, currentAtIndex || null);
    }
  }

  renderTotals(totals, rows.length, visible.length);

  if (visible.length === 0) {
    emptyState.hidden = false;
    setText(emptyState, query ? `No processes matching "${filterText.trim()}"` : "No running processes");
  } else {
    emptyState.hidden = true;
  }

  restoreRowFocus(focusState);
  scheduleSparkDraw();
}

function onSnapshot(snapshot) {
  if (!snapshot || typeof snapshot !== "object") return;
  const savedFocus = captureRowFocus();
  lastSnapshot = snapshot;

  const rows = Array.isArray(snapshot.rows) ? snapshot.rows : [];
  const alivePids = new Set();

  for (const row of rows) {
    alivePids.add(row.pid);
    let hist = cpuHistory.get(row.pid);
    if (!hist) {
      hist = [];
      cpuHistory.set(row.pid, hist);
    }
    hist.push(num(row.cpu));
    if (hist.length > MAX_SAMPLES) {
      hist.shift();
    }
  }

  for (const pid of Array.from(cpuHistory.keys())) {
    if (!alivePids.has(pid)) {
      cpuHistory.delete(pid);
    }
  }

  for (const [pid, entry] of Array.from(rowMap.entries())) {
    if (!alivePids.has(pid)) {
      if (entry.tr.parentNode === tbody) {
        tbody.removeChild(entry.tr);
      }
      rowMap.delete(pid);
      dirtySparklines.delete(pid);
    }
  }

  const totals = snapshot.totals || computeFallbackTotals(rows);
  totalCpuHistory.push(num(totals.cpu));
  if (totalCpuHistory.length > MAX_SAMPLES) {
    totalCpuHistory.shift();
  }

  renderView(savedFocus);
}

function onState(state) {
  if (!state || typeof state !== "object" || !Array.isArray(state.workspaces)) return;
  const ws = state.workspaces.find((w) => w.id === state.activeWorkspace) || state.workspaces[0];
  const theme = ws && ws.theme;
  if (!theme || typeof theme !== "object") return;
  const root = document.documentElement;
  if (typeof theme.accent === "string" && theme.accent.trim()) {
    root.style.setProperty("--accent", theme.accent.trim());
  }
  const nebula = Array.isArray(theme.nebula) ? theme.nebula : null;
  const wsA = (nebula && nebula[0]) || theme.wsA;
  const wsB = (nebula && nebula[1]) || theme.wsB;
  const wsC = (nebula && nebula[2]) || theme.wsC;
  if (typeof wsA === "string" && wsA.trim()) root.style.setProperty("--ws-a", wsA.trim());
  if (typeof wsB === "string" && wsB.trim()) root.style.setProperty("--ws-b", wsB.trim());
  if (typeof wsC === "string" && wsC.trim()) root.style.setProperty("--ws-c", wsC.trim());
  redrawAllSparklines();
}

function onPower(power) {
  const saver = Boolean(power && power.batterySaver);
  document.body.classList.toggle("battery-saver", saver);
  powerPillEl.hidden = !saver;
}

function onMods(mods) {
  const list = Array.isArray(mods) ? mods : [];
  const enabledFiles = new Set();

  for (const mod of list) {
    if (!mod || !mod.file || !mod.enabled) continue;
    enabledFiles.add(mod.file);
    let styleEl = modStyles.get(mod.file);
    if (!styleEl) {
      styleEl = document.createElement("style");
      styleEl.dataset.mod = mod.file;
      document.head.appendChild(styleEl);
      modStyles.set(mod.file, styleEl);
    }
    const css = typeof mod.css === "string" ? mod.css : "";
    if (styleEl.textContent !== css) {
      styleEl.textContent = css;
    }
  }

  for (const [file, styleEl] of Array.from(modStyles.entries())) {
    if (!enabledFiles.has(file)) {
      styleEl.remove();
      modStyles.delete(file);
    }
  }

  redrawAllSparklines();
}

function redrawAllSparklines() {
  for (const [pid, entry] of rowMap.entries()) {
    if (entry.canvas.isConnected) {
      dirtySparklines.add(pid);
    }
  }
  dirtySparklines.add(TOTAL_SPARK_KEY);
  scheduleSparkDraw();
}

tbody.addEventListener("focusin", (e) => {
  const tr = e.target.closest("tr");
  if (tr && tr.parentNode === tbody) {
    syncRowTabIndex(tr.dataset.pid);
  }
});

tbody.addEventListener("keydown", (e) => {
  if (e.altKey || e.ctrlKey || e.metaKey) return;
  if (e.target.tagName !== "TR" || e.target.parentNode !== tbody) return;
  const rows = tbody.children;
  if (rows.length === 0) return;
  const idx = Array.prototype.indexOf.call(rows, e.target);
  if (idx === -1) return;
  let nextIdx = -1;
  if (e.key === "ArrowDown") {
    nextIdx = Math.min(rows.length - 1, idx + 1);
  } else if (e.key === "ArrowUp") {
    nextIdx = Math.max(0, idx - 1);
  } else if (e.key === "Home") {
    nextIdx = 0;
  } else if (e.key === "End") {
    nextIdx = rows.length - 1;
  } else {
    return;
  }
  e.preventDefault();
  const targetRow = rows[nextIdx];
  if (targetRow && targetRow !== e.target) {
    syncRowTabIndex(targetRow.dataset.pid);
    targetRow.focus();
  }
});

for (const btn of sortButtons) {
  btn.addEventListener("click", () => {
    const col = btn.dataset.sort;
    if (!col) return;
    if (sortCol === col) {
      sortDir = sortDir === "asc" ? "desc" : "asc";
    } else {
      sortCol = col;
      sortDir = TEXT_SORT_COLS.has(col) ? "asc" : "desc";
    }
    updateSortIndicators();
    renderView();
  });
}

filterInput.addEventListener("input", () => {
  filterText = filterInput.value;
  filterClear.hidden = filterText.length === 0;
  renderView();
});

filterInput.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && filterInput.value) {
    filterInput.value = "";
    filterText = "";
    filterClear.hidden = true;
    renderView();
  }
});

filterClear.addEventListener("click", () => {
  filterInput.value = "";
  filterText = "";
  filterClear.hidden = true;
  filterInput.focus();
  renderView();
});

document.addEventListener("keydown", (e) => {
  if (e.key === "/" && !e.ctrlKey && !e.metaKey && !e.altKey) {
    const tag = document.activeElement ? document.activeElement.tagName : "";
    if (tag !== "INPUT" && tag !== "TEXTAREA") {
      e.preventDefault();
      filterInput.focus();
    }
  }
});

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
if (typeof darkQuery.addEventListener === "function") {
  darkQuery.addEventListener("change", redrawAllSparklines);
}

window.addEventListener("resize", redrawAllSparklines);

window.addEventListener("pagehide", () => {
  if (sparkRaf) {
    cancelAnimationFrame(sparkRaf);
    sparkRaf = 0;
  }
  dirtySparklines.clear();
  send({ cmd: "taskmgr.subscribe", on: false });
});

updateSortIndicators();

const b = bridge();
if (b && typeof b.on === "function") {
  b.on("taskmgr", onSnapshot);
  b.on("state", onState);
  b.on("power", onPower);
  b.on("mods", onMods);
}

send({ cmd: "taskmgr.subscribe", on: true });
send({ cmd: "mods.list" });
