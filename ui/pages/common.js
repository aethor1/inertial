const noopBridge = {
  send() {
    return undefined;
  },
  on() {
    return () => {};
  }
};

export const inertial = window.inertial || noopBridge;

function extractTheme(input) {
  if (!input || typeof input !== "object") return null;
  if (Array.isArray(input.workspaces)) {
    const ws = input.workspaces.find((w) => w.id === input.activeWorkspace) || input.workspaces[0];
    return ws && ws.theme ? ws.theme : null;
  }
  if (input.theme && typeof input.theme === "object") return input.theme;
  if ("accent" in input || "gradient" in input || "nebula" in input || "wsA" in input) {
    return input;
  }
  return null;
}

export function applyTheme(state) {
  const theme = extractTheme(state);
  if (!theme) return;
  const root = document.documentElement;
  root.dataset.theme = "dark";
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
}

if (inertial && typeof inertial.on === "function") {
  inertial.on("power", (power) => {
    document.body.classList.toggle("battery-saver", Boolean(power && power.batterySaver));
  });
}

export function request(cmd, args = {}, eventName = "", timeoutMs = 300) {
  return new Promise((resolve) => {
    let settled = false;
    let unsub = null;

    const finish = (value) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (typeof unsub === "function") unsub();
      resolve(value);
    };

    const timer = setTimeout(() => finish(undefined), timeoutMs);

    if (eventName && inertial && typeof inertial.on === "function") {
      unsub = inertial.on(eventName, (data) => {
        if (data !== undefined) finish(data);
      });
    }

    try {
      const res = inertial && typeof inertial.send === "function"
        ? inertial.send({ cmd, ...(args || {}) })
        : undefined;
      Promise.resolve(res).then(
        (value) => {
          if (value !== undefined) {
            finish(value);
          } else if (!eventName) {
            finish(undefined);
          }
        },
        () => {
          if (!eventName) finish(undefined);
        }
      );
    } catch {
      if (!eventName) finish(undefined);
    }
  });
}

export function safeImageSrc(src) {
  if (typeof src !== "string") return "";
  const trimmed = src.trim();
  if (!trimmed) return "";
  try {
    const parsed = new URL(trimmed);
    if (
      parsed.protocol === "data:" ||
      parsed.protocol === "http:" ||
      parsed.protocol === "https:" ||
      parsed.protocol === "file:"
    ) {
      return trimmed;
    }
  } catch {}
  return "";
}

export function isHttpUrl(url) {
  if (typeof url !== "string") return false;
  const trimmed = url.trim();
  if (!trimmed) return false;
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

export function fallbackLetter(title, url) {
  const cleanTitle = String(title || "").trim();
  const m1 = cleanTitle.match(/[A-Za-z0-9]/);
  if (m1) return m1[0].toUpperCase();
  try {
    const host = new URL(String(url || "")).hostname.replace(/^www\./, "");
    const m2 = host.match(/[A-Za-z0-9]/);
    if (m2) return m2[0].toUpperCase();
  } catch {}
  return "•";
}

export function formatHost(url) {
  if (!url) return "";
  try {
    const parsed = new URL(url);
    return parsed.hostname.replace(/^www\./, "") || url;
  } catch {
    return url;
  }
}

export function createFaviconEl(src, title, url, sizeClass = "") {
  const wrap = document.createElement("span");
  wrap.className = sizeClass ? `page-favicon ${sizeClass}` : "page-favicon";

  const showFallback = () => {
    wrap.textContent = "";
    const letter = document.createElement("span");
    letter.className = "page-favicon-letter";
    letter.textContent = fallbackLetter(title, url);
    wrap.appendChild(letter);
  };

  const safeSrc = safeImageSrc(src);
  if (!safeSrc) {
    showFallback();
    return wrap;
  }

  const img = document.createElement("img");
  img.alt = "";
  img.decoding = "async";
  img.referrerPolicy = "no-referrer";
  img.src = safeSrc;
  img.addEventListener(
    "error",
    () => {
      img.hidden = true;
      showFallback();
    },
    { once: true }
  );
  wrap.appendChild(img);
  return wrap;
}
