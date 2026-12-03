import { applyTheme, inertial, isHttpUrl } from "./common.js";

const VARIANTS = {
  offline: {
    heading: "You're offline",
    desc: "Inertial can't reach the internet right now. Check your network cables, Wi-Fi, or router and try again.",
    danger: false,
    icon: '<path d="M2.5 6.8a11 11 0 0 1 11 0M5.2 9.8a7 7 0 0 1 5.6 0M8 13.2h.01M2.5 2.5l11 11"/>'
  },
  dns: {
    heading: "Server address not found",
    desc: "The domain name could not be resolved. Check for typos in the web address or verify your DNS settings.",
    danger: false,
    icon: '<circle cx="8" cy="8" r="5.5"/><path d="M2.8 8h10.4M8 2.5c1.5 1.5 2.2 3.4 2.2 5.5S9.5 12 8 13.5C6.5 12 5.8 10.1 5.8 8S6.5 4 8 2.5zM11.6 11.6l2.4 2.4"/>'
  },
  crash: {
    heading: "This tab crashed",
    desc: "Something went wrong while displaying this page and its renderer process stopped unexpectedly.",
    danger: true,
    icon: '<rect x="2" y="2.8" width="12" height="10.4" rx="2"/><path d="M5.5 6.5l1.8 1.8M7.3 6.5L5.5 8.3M9 6.5l1.8 1.8M10.8 6.5L9 8.3M5.8 11a3.2 3.2 0 0 1 4.4 0"/>'
  },
  cert: {
    heading: "Your connection is not private",
    desc: "The site's security certificate could not be verified. Attackers might be trying to intercept your connection.",
    danger: true,
    icon: '<path d="M8 2.2l5 2v3.6c0 3.2-2.1 5.5-5 6.4-2.9-.9-5-3.2-5-6.4V4.2l5-2z"/><path d="M8 5.8v3M8 11h.01"/>'
  },
  unknown: {
    heading: "This page couldn't be loaded",
    desc: "An unexpected network or browser error interrupted loading this page.",
    danger: true,
    icon: '<circle cx="8" cy="8" r="5.8"/><path d="M8 5v3.6M8 11.2h.01"/>'
  }
};

function resolveVariant(rawCode) {
  const code = String(rawCode || "").trim();
  const lower = code.toLowerCase();
  if (lower === "offline" || lower === "err_internet_disconnected") return "offline";
  if (lower === "dns" || lower === "err_name_not_resolved" || lower === "err_name_resolution_failed") {
    return "dns";
  }
  if (lower === "crash") return "crash";
  if (lower === "cert" || lower.startsWith("err_cert_")) return "cert";
  if (/^-?\d+$/.test(code)) {
    const num = Number(code);
    if (num === -106) return "offline";
    if (num === -105 || num === -137) return "dns";
    if (num <= -200 && num >= -299) return "cert";
  }
  return "unknown";
}

const params = new URLSearchParams(window.location.search);
const codeParam = params.get("code") || "";
const urlParam = params.get("url") || "";
const idParam = params.get("id") || "";

const iconEl = document.getElementById("error-icon");
const headingEl = document.getElementById("error-heading");
const descEl = document.getElementById("error-desc");
const codePill = document.getElementById("error-code-pill");
const urlEl = document.getElementById("error-url");
const retryBtn = document.getElementById("retry-btn");

let currentState = null;

const variantKey = resolveVariant(codeParam);
const variant = VARIANTS[variantKey];

document.title = `${variant.heading} — Inertial`;
headingEl.textContent = variant.heading;
descEl.textContent = variant.desc;
iconEl.classList.toggle("danger", variant.danger);
iconEl.innerHTML = `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${variant.icon}</svg>`;

if (codeParam) {
  codePill.textContent = codeParam;
  codePill.hidden = false;
}

if (urlParam) {
  urlEl.textContent = urlParam;
  urlEl.hidden = false;
}

retryBtn.addEventListener("click", () => {
  const id = idParam || (currentState ? currentState.activeTab : null) || null;
  if (isHttpUrl(urlParam)) {
    inertial.send({ cmd: "nav.go", id, url: urlParam.trim() });
  } else {
    inertial.send({ cmd: "nav.reload", id });
  }
});

if (typeof inertial.on === "function") {
  inertial.on("state", (state) => {
    if (!state || typeof state !== "object") return;
    currentState = state;
    applyTheme(state);
  });
}

retryBtn.focus();
