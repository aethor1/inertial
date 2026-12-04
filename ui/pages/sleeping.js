import { applyTheme, inertial, safeImageSrc } from "./common.js";

const params = new URLSearchParams(window.location.search);
const urlParam = params.get("url") || "";
const titleParam = params.get("title") || "";
const faviconParam = params.get("favicon") || "";
const shotParam = params.get("shot") || "";
const idParam = params.get("id") || "";

const faviconSlot = document.getElementById("favicon-slot");
const titleEl = document.getElementById("tab-title");
const urlEl = document.getElementById("tab-url");
const shotBackdrop = document.getElementById("shot-backdrop");
const shotBg = document.getElementById("shot-bg");
const shotCard = document.getElementById("shot-card");
const shotImg = document.getElementById("shot-img");
const restoreBtn = document.getElementById("restore-btn");

let currentState = null;
let woke = false;
let pendingWake = false;
let pendingTimer = 0;

if (titleParam) {
  document.title = titleParam;
}
titleEl.textContent = titleParam || urlParam || "Sleeping Tab";

const safeFavicon = safeImageSrc(faviconParam);
if (safeFavicon) {
  const img = document.createElement("img");
  img.alt = "";
  img.decoding = "async";
  img.referrerPolicy = "no-referrer";
  img.className = "sleeping-favicon";
  img.addEventListener(
    "load",
    () => {
      faviconSlot.textContent = "";
      faviconSlot.classList.add("has-favicon");
      faviconSlot.appendChild(img);
    },
    { once: true }
  );
  img.src = safeFavicon;
}

if (urlParam) {
  urlEl.textContent = urlParam;
  urlEl.hidden = false;
}

const safeShot = safeImageSrc(shotParam);
if (safeShot) {
  shotBackdrop.hidden = false;
  shotCard.hidden = false;

  shotBg.referrerPolicy = "no-referrer";
  shotBg.addEventListener(
    "error",
    () => {
      shotBg.hidden = true;
      shotBackdrop.hidden = true;
    },
    { once: true }
  );
  shotBg.src = safeShot;

  shotImg.referrerPolicy = "no-referrer";
  shotImg.addEventListener(
    "error",
    () => {
      shotImg.hidden = true;
      shotCard.hidden = true;
    },
    { once: true }
  );
  shotImg.src = safeShot;
}

function sendWake(targetId) {
  if (woke) return;
  woke = true;
  pendingWake = false;
  if (pendingTimer) {
    clearTimeout(pendingTimer);
    pendingTimer = 0;
  }
  restoreBtn.disabled = true;
  restoreBtn.textContent = "Restoring...";
  inertial.send({ cmd: "tab.wake", id: targetId });
}

function requestWake() {
  if (woke) return;
  if (idParam) {
    sendWake(idParam);
    return;
  }
  if (currentState) {
    sendWake(currentState.activeTab || null);
    return;
  }
  if (pendingWake) return;
  pendingWake = true;
  restoreBtn.disabled = true;
  restoreBtn.textContent = "Restoring...";
  pendingTimer = setTimeout(() => {
    sendWake(currentState ? currentState.activeTab || null : null);
  }, 150);
}

restoreBtn.addEventListener("click", requestWake);

window.addEventListener("focus", requestWake);

document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    requestWake();
  }
});

if (typeof inertial.on === "function") {
  inertial.on("state", (state) => {
    if (!state || typeof state !== "object") return;
    currentState = state;
    applyTheme(state);
    if (pendingWake && !woke) {
      sendWake(state.activeTab || null);
    }
  });
}

if (document.visibilityState === "visible" && document.hasFocus()) {
  requestWake();
}
