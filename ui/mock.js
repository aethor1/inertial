(function () {
  "use strict";

  if (typeof window.inertial !== "undefined") return;

  function clone(value) {
    if (value === undefined) return undefined;
    if (typeof structuredClone === "function") {
      return structuredClone(value);
    }
    return JSON.parse(JSON.stringify(value));
  }

  function svgUri(svg) {
    return "data:image/svg+xml;utf8," + encodeURIComponent(svg);
  }

  function makeBadgeIcon(bg, fg, inner) {
    return svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="' + bg + '"/>' +
        '<g fill="' + fg + '" stroke="' + fg + '">' + inner + "</g>" +
      "</svg>"
    );
  }

  const ICONS = {
    github: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#181717"/>' +
        '<path fill="#ffffff" d="M12 4.5a7.5 7.5 0 0 0-2.37 14.62c.38.07.52-.16.52-.36v-1.27c-2.1.46-2.54-1.01-2.54-1.01-.34-.88-.84-1.11-.84-1.11-.69-.47.05-.46.05-.46.76.05 1.16.78 1.16.78.68 1.16 1.78.82 2.21.63.07-.49.26-.82.48-1.01-1.68-.19-3.44-.84-3.44-3.73 0-.82.3-1.5.78-2.02-.08-.19-.34-.96.07-2 0 0 .64-.2 2.08.77a7.2 7.2 0 0 1 3.78 0c1.44-.97 2.08-.77 2.08-.77.41 1.04.15 1.81.07 2 .49.52.78 1.2.78 2.02 0 2.9-1.77 3.54-3.45 3.72.27.24.51.7.51 1.41v2.09c0 .2.14.44.52.36A7.5 7.5 0 0 0 12 4.5Z"/>' +
      "</svg>"
    ),
    gmail: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#ffffff"/>' +
        '<path fill="#ea4335" d="M4 7.5v9a1.5 1.5 0 0 0 1.5 1.5H7V11l5 3.75L17 11v7h1.5A1.5 1.5 0 0 0 20 16.5v-9A1.5 1.5 0 0 0 17.6 6.3L12 10.5 6.4 6.3A1.5 1.5 0 0 0 4 7.5Z"/>' +
        '<path fill="#4285f4" d="M4 7.5v9A1.5 1.5 0 0 0 5.5 18H7v-7L4 8.75Z"/>' +
        '<path fill="#34a853" d="M20 7.5v9a1.5 1.5 0 0 1-1.5 1.5H17v-7l3-2.25Z"/>' +
      "</svg>"
    ),
    calendar: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#1a73e8"/>' +
        '<rect x="5" y="7" width="14" height="12" rx="2" fill="#ffffff"/>' +
        '<rect x="5" y="7" width="14" height="3.5" rx="1" fill="#4285f4"/>' +
        '<text x="12" y="16.5" text-anchor="middle" font-family="sans-serif" font-size="7.5" font-weight="700" fill="#1a73e8">19</text>' +
      "</svg>"
    ),
    claude: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#d97757"/>' +
        '<path stroke="#fff7f0" stroke-width="1.8" stroke-linecap="round" d="M12 5v14M5 12h14M7.05 7.05l9.9 9.9M16.95 7.05l-9.9 9.9"/>' +
      "</svg>"
    ),
    youtube: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#ff0033"/>' +
        '<polygon points="9.5,7.5 17,12 9.5,16.5" fill="#ffffff"/>' +
      "</svg>"
    ),
    hn: makeBadgeIcon(
      "#ff6600",
      "#ffffff",
      '<path stroke="none" d="M7.2 6h2.2l2.6 5.2L14.6 6h2.2l-3.8 7.1V18h-2v-4.9L7.2 6Z"/>'
    ),
    article: makeBadgeIcon(
      "#334155",
      "#e2e8f0",
      '<rect x="6" y="7" width="12" height="1.8" rx=".9" stroke="none"/><rect x="6" y="11" width="12" height="1.8" rx=".9" stroke="none"/><rect x="6" y="15" width="8" height="1.8" rx=".9" stroke="none"/>'
    ),
    spotify: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#1db954"/>' +
        '<path fill="none" stroke="#121212" stroke-width="1.8" stroke-linecap="round" d="M6.5 9.2c3.5-1.1 7.6-.8 11 .9M7.4 12.6c2.9-.8 6.2-.6 9 .7M8.4 15.8c2.2-.6 4.7-.4 6.9.6"/>' +
      "</svg>"
    ),
    canvas: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#e13f2b"/>' +
        '<circle cx="12" cy="12" r="5" fill="none" stroke="#ffffff" stroke-width="2" stroke-dasharray="2.4 2.8"/>' +
        '<circle cx="12" cy="12" r="1.8" fill="#ffffff"/>' +
      "</svg>"
    ),
    book: makeBadgeIcon(
      "#15803d",
      "#f0fdf4",
      '<path fill="none" stroke-width="1.8" stroke-linejoin="round" d="M5.5 7.5c2 0 4.5.4 6.5 1.8 2-1.4 4.5-1.8 6.5-1.8v9.5c-2 0-4.5.4-6.5 1.8-2-1.4-4.5-1.8-6.5-1.8V7.5Z"/>'
    ),
    scholar: makeBadgeIcon(
      "#2563eb",
      "#ffffff",
      '<polygon stroke="none" points="12,5.5 4.5,9.5 12,13.5 19.5,9.5"/><path fill="none" stroke-width="1.8" d="M7.5 11.8v3.7c0 1.2 2 2.2 4.5 2.2s4.5-1 4.5-2.2v-3.7"/>'
    ),
    docs: makeBadgeIcon(
      "#3b82f6",
      "#ffffff",
      '<rect x="6.5" y="6" width="11" height="12" rx="1.5" fill="none" stroke-width="1.6"/><path stroke-width="1.5" d="M9 10h6M9 13h6M9 16h4"/>'
    ),
    rust: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#dea584"/>' +
        '<circle cx="12" cy="12" r="6" fill="none" stroke="#1c1917" stroke-width="2" stroke-dasharray="3 1.7"/>' +
        '<text x="12" y="15" text-anchor="middle" font-family="serif" font-size="9.5" font-weight="700" fill="#1c1917">R</text>' +
      "</svg>"
    ),
    mdn: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#1b1b1b"/>' +
        '<path fill="#83d0f2" d="M5 17V7h2.4l2.1 4.4L11.6 7H14v10h-2v-6.2l-2.5 5-2.5-5V17H5Zm11.2 0V7h2.3L19 7v10h-2.8Z"/>' +
      "</svg>"
    ),
    taskmgr: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#0f172a"/>' +
        '<polyline fill="none" stroke="#38bdf8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" points="4,14 8,14 10,8 13.5,16.5 16,11.5 20,11.5"/>' +
      "</svg>"
    ),
    inertial: svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="#4f46e5"/>' +
        '<circle cx="12" cy="12" r="5.5" fill="none" stroke="#e0e7ff" stroke-width="2"/>' +
        '<circle cx="12" cy="12" r="2" fill="#e0e7ff"/>' +
      "</svg>"
    )
  };

  function makeLetterIcon(label) {
    const ch = (label || "W").charAt(0).toUpperCase();
    const palette = ["#4f46e5", "#0ea5e9", "#10b981", "#f59e0b", "#ec4899", "#8b5cf6"];
    let hash = 0;
    for (let i = 0; i < label.length; i += 1) {
      hash = (hash * 31 + label.charCodeAt(i)) >>> 0;
    }
    const bg = palette[hash % palette.length];
    return svgUri(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' +
        '<rect width="24" height="24" rx="6" fill="' + bg + '"/>' +
        '<text x="12" y="16" text-anchor="middle" font-family="sans-serif" font-size="11" font-weight="700" fill="#ffffff">' + ch + "</text>" +
      "</svg>"
    );
  }

  function faviconForUrl(url) {
    if (!url || url === "https://start.inertial.local") return ICONS.inertial;
    if (url === "inertial://taskmanager") return ICONS.taskmgr;
    const lower = url.toLowerCase();
    if (lower.includes("github.com")) return ICONS.github;
    if (lower.includes("mail.google.com")) return ICONS.gmail;
    if (lower.includes("calendar.google.com")) return ICONS.calendar;
    if (lower.includes("claude.ai")) return ICONS.claude;
    if (lower.includes("youtube.com") || lower.includes("youtu.be")) return ICONS.youtube;
    if (lower.includes("news.ycombinator.com")) return ICONS.hn;
    if (lower.includes("spotify.com")) return ICONS.spotify;
    if (lower.includes("canvas.")) return ICONS.canvas;
    if (lower.includes("scholar.google.com")) return ICONS.scholar;
    if (lower.includes("docs.google.com")) return ICONS.docs;
    if (lower.includes("rust-lang.org")) return ICONS.rust;
    if (lower.includes("developer.mozilla.org")) return ICONS.mdn;
    try {
      const host = new URL(url).hostname.replace(/^www\./, "");
      return makeLetterIcon(host || "W");
    } catch (e) {
      return ICONS.inertial;
    }
  }

  function normalizeUrl(raw) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return "https://start.inertial.local";
    if (/^(https?|inertial|about|file):\/\//i.test(trimmed)) return trimmed;
    if (/^[a-z0-9-]+(\.[a-z0-9-]+)+([/:?#].*)?$/i.test(trimmed)) {
      return "https://" + trimmed;
    }
    return "https://www.google.com/search?q=" + encodeURIComponent(trimmed);
  }

  function capitalizeWord(str) {
    if (!str) return "";
    return str.charAt(0).toUpperCase() + str.slice(1);
  }

  function deriveTitle(url) {
    if (!url || url === "https://start.inertial.local") return "New Tab";
    if (url === "inertial://taskmanager") return "Task Manager";
    try {
      const parsed = new URL(url);
      const host = parsed.hostname.replace(/^www\./, "");
      if (host.includes("google.") && parsed.pathname === "/search") {
        const q = parsed.searchParams.get("q");
        if (q) return q + " - Google Search";
      }
      const hostParts = host.split(".");
      const site = capitalizeWord(hostParts.length >= 2 ? hostParts[hostParts.length - 2] : hostParts[0] || "Page");
      const segments = parsed.pathname.split("/").filter(Boolean);
      if (segments.length > 0) {
        const tail = decodeURIComponent(segments[segments.length - 1])
          .replace(/[-_]+/g, " ")
          .replace(/\.[a-z0-9]+$/i, "")
          .trim();
        if (tail && tail.length <= 42) {
          return capitalizeWord(tail) + " - " + site;
        }
      }
      return site;
    } catch (e) {
      return url;
    }
  }

  const now = Date.now();
  const MIN = 60 * 1000;

  const state = {
    activeWorkspace: "ws-personal",
    workspaces: [
      {
        id: "ws-personal",
        name: "Personal",
        icon: "home",
        theme: {
          accent: "#6d8cff",
          gradient: ["#171b2e", "#1f2544", "#2a1f3d"],
          grain: 0.22,
          mode: "dark"
        }
      },
      {
        id: "ws-school",
        name: "School",
        icon: "book",
        theme: {
          accent: "#22a06b",
          gradient: ["#eaf4ef", "#dfeee7", "#e8f0f6"],
          grain: 0.14,
          mode: "light"
        }
      },
      {
        id: "ws-dev",
        name: "Dev",
        icon: "code",
        theme: {
          accent: "#f59e0b",
          gradient: ["#18141a", "#261c24", "#1b242c"],
          grain: 0.28,
          mode: "dark"
        }
      }
    ],
    essentials: [
      {
        id: "ess-github",
        url: "https://github.com",
        title: "GitHub",
        favicon: ICONS.github
      },
      {
        id: "ess-gmail",
        url: "https://mail.google.com",
        title: "Gmail",
        favicon: ICONS.gmail
      },
      {
        id: "ess-calendar",
        url: "https://calendar.google.com",
        title: "Calendar",
        favicon: ICONS.calendar
      },
      {
        id: "ess-claude",
        url: "https://claude.ai",
        title: "Claude",
        favicon: ICONS.claude
      },
      {
        id: "ess-youtube",
        url: "https://www.youtube.com",
        title: "YouTube",
        favicon: ICONS.youtube
      }
    ],
    folders: [
      {
        id: "f-reading",
        workspace: "ws-personal",
        name: "Reading",
        collapsed: false
      },
      {
        id: "f-articles",
        workspace: "ws-personal",
        name: "Saved Articles",
        collapsed: false,
        parent: "f-reading"
      },
      {
        id: "f-courses",
        workspace: "ws-school",
        name: "CS 301",
        collapsed: false
      }
    ],
    tabs: [
      {
        id: "t-1",
        workspace: "ws-personal",
        pinned: true,
        url: "https://mail.google.com/mail/u/0/#inbox",
        title: "Inbox (3) - Gmail",
        favicon: ICONS.gmail,
        loading: false,
        audible: false,
        muted: false,
        sleep: "live",
        lastActive: now
      },
      {
        id: "t-2",
        workspace: "ws-personal",
        folder: "f-reading",
        pinned: false,
        url: "https://news.ycombinator.com",
        title: "Hacker News",
        favicon: ICONS.hn,
        loading: false,
        audible: false,
        muted: false,
        sleep: "throttled",
        lastActive: now - 14 * MIN
      },
      {
        id: "t-3",
        workspace: "ws-personal",
        folder: "f-articles",
        pinned: false,
        url: "https://danluu.com/input-lag/",
        title: "Computer latency: 1977-2017",
        favicon: ICONS.article,
        loading: false,
        audible: false,
        muted: false,
        sleep: "frozen",
        lastActive: now - 52 * MIN
      },
      {
        id: "t-4",
        workspace: "ws-personal",
        pinned: false,
        url: "https://open.spotify.com/playlist/37i9dQZF1DX8Uebhn9wzrS",
        title: "Chill Lofi Study Beats - Spotify",
        favicon: ICONS.spotify,
        loading: false,
        audible: true,
        muted: false,
        sleep: "live",
        lastActive: now - 3 * MIN
      },
      {
        id: "t-5",
        workspace: "ws-personal",
        pinned: false,
        url: "https://www.youtube.com/watch?v=browser-arch",
        title: "Browser Rendering Pipeline Deep Dive - YouTube",
        favicon: ICONS.youtube,
        loading: false,
        audible: false,
        muted: false,
        sleep: "discarded",
        lastActive: now - 185 * MIN
      },
      {
        id: "t-6",
        workspace: "ws-school",
        pinned: true,
        url: "https://canvas.university.edu/courses/301",
        title: "CS 301: Operating Systems - Canvas",
        favicon: ICONS.canvas,
        loading: false,
        audible: false,
        muted: false,
        sleep: "throttled",
        lastActive: now - 28 * MIN
      },
      {
        id: "t-7",
        workspace: "ws-school",
        folder: "f-courses",
        pinned: false,
        url: "https://pages.cs.wisc.edu/~remzi/OSTEP/",
        title: "Operating Systems: Three Easy Pieces",
        favicon: ICONS.book,
        loading: false,
        audible: false,
        muted: false,
        sleep: "frozen",
        lastActive: now - 75 * MIN
      },
      {
        id: "t-8",
        workspace: "ws-school",
        folder: "f-courses",
        pinned: false,
        url: "https://scholar.google.com/scholar?q=virtual+memory+paging",
        title: "virtual memory paging - Google Scholar",
        favicon: ICONS.scholar,
        loading: false,
        audible: false,
        muted: false,
        sleep: "discarded",
        lastActive: now - 240 * MIN
      },
      {
        id: "t-9",
        workspace: "ws-school",
        pinned: false,
        url: "https://docs.google.com/document/d/lab4-report",
        title: "Lab 4 Report - Google Docs",
        favicon: ICONS.docs,
        loading: false,
        audible: false,
        muted: false,
        sleep: "live",
        lastActive: now - 9 * MIN
      },
      {
        id: "t-10",
        workspace: "ws-dev",
        pinned: true,
        url: "https://github.com/inertial-browser/inertial",
        title: "inertial-browser/inertial: Windows browser shell",
        favicon: ICONS.github,
        loading: false,
        audible: false,
        muted: false,
        sleep: "live",
        lastActive: now - 5 * MIN
      },
      {
        id: "t-11",
        workspace: "ws-dev",
        pinned: false,
        url: "https://doc.rust-lang.org/std/sync/index.html",
        title: "std::sync - Rust Documentation",
        favicon: ICONS.rust,
        loading: false,
        audible: false,
        muted: false,
        sleep: "live",
        lastActive: now - 1 * MIN
      },
      {
        id: "t-12",
        workspace: "ws-dev",
        pinned: false,
        url: "https://developer.mozilla.org/en-US/docs/Web/CSS/backdrop-filter",
        title: "backdrop-filter - CSS | MDN",
        favicon: ICONS.mdn,
        loading: false,
        audible: false,
        muted: false,
        sleep: "frozen",
        lastActive: now - 95 * MIN
      }
    ],
    activeTab: "t-1",
    split: null,
    glance: null,
    compact: false,
    agentEnabled: false,
    settings: {
      sleepAggressiveness: "balanced",
      batterySaverBehaviour: "auto",
      reduceAnimationsOnBatterySaver: true
    }
  };

  const powerState = {
    onBattery: false,
    batterySaver: false,
    percent: 84
  };

  const mods = [
    {
      file: "rounded-tabs.css",
      enabled: true,
      css: ".tab-item { border-radius: 14px; }\n.essential-tile { border-radius: 14px; }"
    },
    {
      file: "neon-accent.css",
      enabled: false,
      css: ":root { --accent: #ff4fd8; }\n.tab-item.active { box-shadow: 0 0 0 1px var(--accent), 0 0 14px color-mix(in srgb, var(--accent) 40%, transparent); }"
    }
  ];

  let nextTabId = 13;
  let nextWsId = 4;
  let nextEssId = 6;
  let nextFolderId = 4;
  let nextPid = 5100;
  let lastLayout = null;
  let booted = false;
  const closedTabs = [];

  const listeners = new Map();

  window.__inertialEmit = function (event, data) {
    const set = listeners.get(event);
    if (!set || set.size === 0) return;
    const handlers = Array.from(set);
    for (let i = 0; i < handlers.length; i += 1) {
      try {
        handlers[i](clone(data));
      } catch (e) {
        if (typeof console !== "undefined" && console.error) {
          console.error(e);
        }
      }
    }
  };

  let stateEmitTimer = null;
  function scheduleStateEmit() {
    if (stateEmitTimer !== null) clearTimeout(stateEmitTimer);
    stateEmitTimer = setTimeout(function () {
      stateEmitTimer = null;
      window.__inertialEmit("state", state);
    }, 16);
  }

  function emitModsAsync() {
    setTimeout(function () {
      window.__inertialEmit("mods", mods);
    }, 0);
  }

  const MB = 1024 * 1024;
  const KB = 1024;

  function clamp(val, min, max) {
    return Math.max(min, Math.min(max, val));
  }

  function round1(val) {
    return Math.round(val * 10) / 10;
  }

  function walk(val, delta, min, max) {
    return clamp(val + (Math.random() * 2 - 1) * delta, min, max);
  }

  const baseProcs = [
    {
      pid: 4120,
      name: "Inertial Browser",
      kind: "browser",
      cpu: 1.8,
      workingSet: 148 * MB,
      privateBytes: 112 * MB,
      gpuDedicated: 4 * MB,
      gpuShared: 10 * MB,
      gpuEngine: 0.4,
      ioRead: 14 * KB,
      ioWrite: 8 * KB,
      uptimeSec: 4820
    },
    {
      pid: 4284,
      name: "GPU Process",
      kind: "gpu",
      cpu: 4.3,
      workingSet: 196 * MB,
      privateBytes: 158 * MB,
      gpuDedicated: 134 * MB,
      gpuShared: 62 * MB,
      gpuEngine: 7.6,
      ioRead: 2 * KB,
      ioWrite: 1 * KB,
      uptimeSec: 4819
    },
    {
      pid: 4356,
      name: "Inertial Chrome UI",
      kind: "ui",
      cpu: 1.1,
      workingSet: 92 * MB,
      privateBytes: 74 * MB,
      gpuDedicated: 22 * MB,
      gpuShared: 14 * MB,
      gpuEngine: 1.4,
      ioRead: 4 * KB,
      ioWrite: 2 * KB,
      uptimeSec: 4819
    },
    {
      pid: 4492,
      name: "Network Service",
      kind: "network",
      cpu: 0.5,
      workingSet: 46 * MB,
      privateBytes: 34 * MB,
      gpuDedicated: 0,
      gpuShared: 0,
      gpuEngine: 0,
      ioRead: 28 * KB,
      ioWrite: 19 * KB,
      uptimeSec: 4818
    },
    {
      pid: 4608,
      name: "Storage Service",
      kind: "utility",
      cpu: 0.2,
      workingSet: 31 * MB,
      privateBytes: 22 * MB,
      gpuDedicated: 0,
      gpuShared: 0,
      gpuEngine: 0,
      ioRead: 18 * KB,
      ioWrite: 24 * KB,
      uptimeSec: 4817
    },
    {
      pid: 4740,
      name: "Extension: Claude",
      kind: "extension",
      cpu: 0.7,
      workingSet: 58 * MB,
      privateBytes: 44 * MB,
      gpuDedicated: 2 * MB,
      gpuShared: 4 * MB,
      gpuEngine: 0.1,
      ioRead: 3 * KB,
      ioWrite: 2 * KB,
      uptimeSec: 4810
    }
  ];

  const tabPidMap = new Map();
  const tabProcs = new Map();

  function allocTabPid(tabId) {
    let pid = tabPidMap.get(tabId);
    if (!pid) {
      pid = nextPid;
      nextPid += 48;
      tabPidMap.set(tabId, pid);
    }
    return pid;
  }

  function createTabProc(tab) {
    const pid = allocTabPid(tab.id);
    const isFrozen = tab.sleep === "frozen";
    const isThrottled = tab.sleep === "throttled";
    const isAudible = Boolean(tab.audible);
    const isActive = state.activeTab === tab.id;
    const baseMem = isFrozen ? 62 : isThrottled ? 96 : isActive || isAudible ? 178 : 132;
    const ws = Math.round((baseMem + Math.random() * 34) * MB);
    const priv = Math.round(ws * (0.76 + Math.random() * 0.12));
    const ageSec = Math.max(12, Math.floor((Date.now() - (tab.lastActive || Date.now())) / 1000) + 180);

    return {
      pid: pid,
      name: tab.title,
      kind: "tab",
      tabId: tab.id,
      sleep: tab.sleep,
      cpu: isFrozen ? 0 : isThrottled ? round1(0.2 + Math.random() * 0.5) : round1((isActive ? 4.2 : isAudible ? 5.6 : 1.9) + Math.random() * 2.5),
      workingSet: ws,
      privateBytes: priv,
      gpuDedicated: isFrozen ? 0 : Math.round((isThrottled ? 6 : isActive ? 34 : 18) * MB),
      gpuShared: isFrozen ? 2 * MB : Math.round((isThrottled ? 8 : 16) * MB),
      gpuEngine: isFrozen ? 0 : isThrottled ? 0.1 : round1((isActive ? 2.8 : isAudible ? 2.2 : 0.9) + Math.random() * 1.4),
      ioRead: isFrozen ? 0 : Math.round((isThrottled ? 1 : 9) * KB),
      ioWrite: isFrozen ? 0 : Math.round((isThrottled ? 0.5 : 4) * KB),
      netRx: isFrozen ? 0 : isThrottled ? Math.round(Math.random() * 400) : Math.round((isAudible ? 32000 : 8500) * (0.4 + Math.random())),
      netTx: isFrozen ? 0 : isThrottled ? Math.round(Math.random() * 120) : Math.round(1400 * (0.3 + Math.random())),
      uptimeSec: ageSec
    };
  }

  function ensureTabProc(tab) {
    if (!tab || tab.sleep === "discarded") {
      if (tab) tabProcs.delete(tab.id);
      return;
    }
    let proc = tabProcs.get(tab.id);
    if (!proc) {
      proc = createTabProc(tab);
      tabProcs.set(tab.id, proc);
    } else {
      proc.name = tab.title;
      proc.sleep = tab.sleep;
    }
  }

  function removeTabProc(tabId) {
    tabProcs.delete(tabId);
  }

  for (let i = 0; i < state.tabs.length; i += 1) {
    ensureTabProc(state.tabs[i]);
  }

  function tickBaseProc(p) {
    p.uptimeSec += 1;
    if (p.kind === "browser") {
      p.cpu = round1(walk(p.cpu, 0.7, 0.5, 8.5));
      p.workingSet = Math.round(walk(p.workingSet, 2 * MB, 110 * MB, 220 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 1.5 * MB, 85 * MB, 180 * MB));
      p.gpuEngine = round1(walk(p.gpuEngine, 0.3, 0, 2.5));
      p.ioRead = Math.round(walk(p.ioRead, 6 * KB, 0, 80 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 5 * KB, 0, 64 * KB));
    } else if (p.kind === "gpu") {
      p.cpu = round1(walk(p.cpu, 1.6, 1.2, 18));
      p.workingSet = Math.round(walk(p.workingSet, 4 * MB, 140 * MB, 310 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 3 * MB, 110 * MB, 260 * MB));
      p.gpuDedicated = Math.round(walk(p.gpuDedicated, 5 * MB, 80 * MB, 260 * MB));
      p.gpuShared = Math.round(walk(p.gpuShared, 3 * MB, 32 * MB, 128 * MB));
      p.gpuEngine = round1(walk(p.gpuEngine, 2.8, 1.5, 28));
      p.ioRead = Math.round(walk(p.ioRead, 1 * KB, 0, 16 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 1 * KB, 0, 12 * KB));
    } else if (p.kind === "ui") {
      p.cpu = round1(walk(p.cpu, 0.6, 0.2, 5.5));
      p.workingSet = Math.round(walk(p.workingSet, 1.5 * MB, 72 * MB, 140 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 1.2 * MB, 56 * MB, 115 * MB));
      p.gpuDedicated = Math.round(walk(p.gpuDedicated, 1 * MB, 14 * MB, 42 * MB));
      p.gpuShared = Math.round(walk(p.gpuShared, 1 * MB, 8 * MB, 32 * MB));
      p.gpuEngine = round1(walk(p.gpuEngine, 0.6, 0.1, 4.5));
      p.ioRead = Math.round(walk(p.ioRead, 2 * KB, 0, 24 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 1.5 * KB, 0, 16 * KB));
    } else if (p.kind === "network") {
      p.cpu = round1(walk(p.cpu, 0.4, 0.1, 4.0));
      p.workingSet = Math.round(walk(p.workingSet, 1 * MB, 32 * MB, 84 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 0.8 * MB, 24 * MB, 64 * MB));
      p.ioRead = Math.round(walk(p.ioRead, 14 * KB, 0, 160 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 10 * KB, 0, 120 * KB));
    } else if (p.kind === "utility") {
      p.cpu = round1(walk(p.cpu, 0.2, 0, 2.5));
      p.workingSet = Math.round(walk(p.workingSet, 0.6 * MB, 20 * MB, 52 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 0.5 * MB, 14 * MB, 40 * MB));
      p.ioRead = Math.round(walk(p.ioRead, 10 * KB, 0, 96 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 12 * KB, 0, 128 * KB));
    } else {
      p.cpu = round1(walk(p.cpu, 0.5, 0.1, 4.5));
      p.workingSet = Math.round(walk(p.workingSet, 1 * MB, 36 * MB, 96 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 0.8 * MB, 28 * MB, 76 * MB));
      p.gpuEngine = round1(walk(p.gpuEngine, 0.2, 0, 1.2));
      p.ioRead = Math.round(walk(p.ioRead, 2 * KB, 0, 20 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 1.5 * KB, 0, 16 * KB));
    }
  }

  function tickTabProc(p, tab) {
    p.name = tab.title;
    p.sleep = tab.sleep;
    p.uptimeSec += 1;

    if (tab.sleep === "frozen") {
      p.cpu = 0;
      p.gpuDedicated = 0;
      p.gpuEngine = 0;
      p.ioRead = 0;
      p.ioWrite = 0;
      p.netRx = 0;
      p.netTx = 0;
      return;
    }

    if (tab.sleep === "throttled") {
      p.cpu = round1(walk(p.cpu, 0.25, 0, 0.8));
      p.workingSet = Math.round(walk(p.workingSet, 0.6 * MB, 60 * MB, 150 * MB));
      p.privateBytes = Math.round(walk(p.privateBytes, 0.5 * MB, 46 * MB, 125 * MB));
      p.gpuDedicated = Math.round(walk(p.gpuDedicated, 0.5 * MB, 2 * MB, 14 * MB));
      p.gpuShared = Math.round(walk(p.gpuShared, 0.5 * MB, 4 * MB, 16 * MB));
      p.gpuEngine = round1(walk(p.gpuEngine, 0.1, 0, 0.4));
      p.ioRead = Math.round(walk(p.ioRead, 512, 0, 4 * KB));
      p.ioWrite = Math.round(walk(p.ioWrite, 256, 0, 2 * KB));
      p.netRx = Math.round(walk(p.netRx, 200, 0, 1200));
      p.netTx = Math.round(walk(p.netTx, 80, 0, 400));
      return;
    }

    const activeBoost = state.activeTab === tab.id ? 1.5 : 1;
    const audibleBoost = tab.audible ? 1.4 : 1;
    const maxCpu = 18 * activeBoost;
    p.cpu = round1(walk(p.cpu, 1.8 * activeBoost, 0.4, maxCpu));
    p.workingSet = Math.round(walk(p.workingSet, 3 * MB, 82 * MB, 340 * MB));
    p.privateBytes = Math.round(walk(p.privateBytes, 2.4 * MB, 64 * MB, 290 * MB));
    p.gpuDedicated = Math.round(walk(p.gpuDedicated, 2 * MB, 8 * MB, 72 * MB));
    p.gpuShared = Math.round(walk(p.gpuShared, 1.5 * MB, 6 * MB, 44 * MB));
    p.gpuEngine = round1(walk(p.gpuEngine, 1.1 * activeBoost, 0.2, 12 * activeBoost));
    p.ioRead = Math.round(walk(p.ioRead, 6 * KB, 0, 96 * KB));
    p.ioWrite = Math.round(walk(p.ioWrite, 3 * KB, 0, 48 * KB));
    p.netRx = Math.round(walk(p.netRx, 8500 * audibleBoost, 0, 95000 * audibleBoost));
    p.netTx = Math.round(walk(p.netTx, 1200, 0, 16000));
  }

  function tickTaskManager() {
    for (let i = 0; i < baseProcs.length; i += 1) {
      tickBaseProc(baseProcs[i]);
    }
    const aliveIds = new Set();
    for (let i = 0; i < state.tabs.length; i += 1) {
      const tab = state.tabs[i];
      if (tab.sleep !== "discarded") {
        aliveIds.add(tab.id);
        ensureTabProc(tab);
        const proc = tabProcs.get(tab.id);
        if (proc) tickTabProc(proc, tab);
      } else {
        tabProcs.delete(tab.id);
      }
    }
    tabProcs.forEach(function (_, id) {
      if (!aliveIds.has(id)) tabProcs.delete(id);
    });
  }

  function buildTaskSnapshot() {
    const rows = [];
    for (let i = 0; i < baseProcs.length; i += 1) {
      rows.push(clone(baseProcs[i]));
    }
    for (let i = 0; i < state.tabs.length; i += 1) {
      const tab = state.tabs[i];
      if (tab.sleep !== "discarded") {
        ensureTabProc(tab);
        const proc = tabProcs.get(tab.id);
        if (proc) rows.push(clone(proc));
      }
    }
    const totals = {
      cpu: 0,
      workingSet: 0,
      privateBytes: 0,
      gpuDedicated: 0,
      gpuShared: 0,
      gpuEngine: 0,
      ioRead: 0,
      ioWrite: 0,
      netRx: 0,
      netTx: 0
    };
    for (let i = 0; i < rows.length; i += 1) {
      const r = rows[i];
      totals.cpu += r.cpu || 0;
      totals.workingSet += r.workingSet || 0;
      totals.privateBytes += r.privateBytes || 0;
      totals.gpuDedicated += r.gpuDedicated || 0;
      totals.gpuShared += r.gpuShared || 0;
      totals.gpuEngine += r.gpuEngine || 0;
      totals.ioRead += r.ioRead || 0;
      totals.ioWrite += r.ioWrite || 0;
      totals.netRx += r.netRx || 0;
      totals.netTx += r.netTx || 0;
    }
    totals.cpu = round1(totals.cpu);
    totals.gpuEngine = round1(totals.gpuEngine);
    return { rows: rows, totals: totals };
  }

  let taskmgrSubscribed = false;
  let taskmgrInterval = null;

  function emitTaskmgrNow() {
    setTimeout(function () {
      if (taskmgrSubscribed) {
        window.__inertialEmit("taskmgr", buildTaskSnapshot());
      }
    }, 0);
  }

  function findTab(id) {
    for (let i = 0; i < state.tabs.length; i += 1) {
      if (state.tabs[i].id === id) return state.tabs[i];
    }
    return null;
  }

  function findWorkspace(id) {
    for (let i = 0; i < state.workspaces.length; i += 1) {
      if (state.workspaces[i].id === id) return state.workspaces[i];
    }
    return null;
  }

  function findFolder(id) {
    for (let i = 0; i < state.folders.length; i += 1) {
      if (state.folders[i].id === id) return state.folders[i];
    }
    return null;
  }

  function pickMostRecentTab(workspaceId) {
    let best = null;
    for (let i = 0; i < state.tabs.length; i += 1) {
      const t = state.tabs[i];
      if (t.workspace === workspaceId) {
        if (!best || (t.lastActive || 0) > (best.lastActive || 0)) {
          best = t;
        }
      }
    }
    return best;
  }

  function switchWorkspace(wsId) {
    const ws = findWorkspace(wsId);
    if (!ws) return;
    state.activeWorkspace = ws.id;
    state.split = null;
    state.glance = null;
    const recent = pickMostRecentTab(ws.id);
    if (recent) {
      state.activeTab = recent.id;
      recent.sleep = "live";
      recent.lastActive = Date.now();
      ensureTabProc(recent);
    } else {
      state.activeTab = null;
    }
    scheduleStateEmit();
  }

  function closeTabById(tabId) {
    const idx = state.tabs.findIndex(function (t) {
      return t.id === tabId;
    });
    if (idx === -1) return false;
    const removed = state.tabs.splice(idx, 1)[0];
    if (removed) {
      closedTabs.push(clone(removed));
      if (closedTabs.length > 30) {
        closedTabs.shift();
      }
    }
    removeTabProc(tabId);

    if (state.split && Array.isArray(state.split.tabIds)) {
      const remaining = state.split.tabIds.filter(function (id) {
        return id !== tabId;
      });
      if (remaining.length < 2) {
        state.split = null;
      } else {
        state.split.tabIds = remaining;
        state.split.ratios = remaining.map(function () {
          return 1 / remaining.length;
        });
      }
    }

    if (state.activeTab === tabId) {
      const next = pickMostRecentTab(state.activeWorkspace);
      if (next) {
        state.activeTab = next.id;
        next.sleep = "live";
        next.lastActive = Date.now();
        ensureTabProc(next);
      } else {
        state.activeTab = null;
      }
    }
    return true;
  }

  const navTimers = new Map();

  function pulseTabLoad(tabId) {
    const tab = findTab(tabId);
    if (!tab) return;
    tab.loading = true;
    tab.sleep = "live";
    tab.lastActive = Date.now();
    ensureTabProc(tab);
    scheduleStateEmit();

    const prev = navTimers.get(tabId);
    if (prev) clearTimeout(prev);
    const timer = setTimeout(function () {
      navTimers.delete(tabId);
      const current = findTab(tabId);
      if (current) {
        current.loading = false;
        scheduleStateEmit();
      }
    }, 450);
    navTimers.set(tabId, timer);
  }

  function handleCommand(msg) {
    if (!msg || typeof msg.cmd !== "string") return;

    switch (msg.cmd) {
      case "tab.new": {
        const wsId = msg.workspace && findWorkspace(msg.workspace)
          ? msg.workspace
          : state.activeWorkspace;
        const hasUrl = typeof msg.url === "string" && msg.url.trim().length > 0;
        const url = hasUrl ? normalizeUrl(msg.url) : "https://start.inertial.local";
        const title = url === "inertial://taskmanager"
          ? "Task Manager"
          : hasUrl
            ? deriveTitle(url)
            : "New Tab";
        const tab = {
          id: "t-" + (nextTabId++),
          workspace: wsId,
          pinned: false,
          url: url,
          title: title,
          favicon: faviconForUrl(url),
          loading: false,
          audible: false,
          muted: false,
          sleep: "live",
          lastActive: Date.now()
        };
        state.tabs.push(tab);
        state.activeWorkspace = wsId;
        state.activeTab = tab.id;
        state.split = null;
        ensureTabProc(tab);
        scheduleStateEmit();
        break;
      }

      case "tab.activate": {
        const tab = findTab(msg.id);
        if (!tab) return;
        state.activeTab = tab.id;
        state.activeWorkspace = tab.workspace;
        if (state.split && Array.isArray(state.split.tabIds) && !state.split.tabIds.includes(tab.id)) {
          state.split = null;
        }
        tab.sleep = "live";
        tab.lastActive = Date.now();
        ensureTabProc(tab);
        scheduleStateEmit();
        break;
      }

      case "tab.close": {
        if (closeTabById(msg.id)) {
          scheduleStateEmit();
        }
        break;
      }

      case "tab.reopen": {
        if (closedTabs.length === 0) return;
        const tab = closedTabs.pop();
        if (!findWorkspace(tab.workspace)) {
          tab.workspace = state.activeWorkspace;
          delete tab.folder;
        } else if (tab.folder) {
          const f = findFolder(tab.folder);
          if (!f || f.workspace !== tab.workspace) {
            delete tab.folder;
          }
        }
        tab.sleep = "live";
        tab.loading = false;
        tab.audible = false;
        tab.lastActive = Date.now();
        state.tabs.push(tab);
        state.activeWorkspace = tab.workspace;
        state.activeTab = tab.id;
        state.split = null;
        ensureTabProc(tab);
        scheduleStateEmit();
        break;
      }

      case "tab.move": {
        const tabIdx = state.tabs.findIndex(function (t) {
          return t.id === msg.id;
        });
        if (tabIdx === -1) return;
        const tab = state.tabs[tabIdx];
        const prevWorkspace = tab.workspace;
        if (msg.workspace && findWorkspace(msg.workspace)) {
          tab.workspace = msg.workspace;
        }
        const hasFolderField = Object.prototype.hasOwnProperty.call(msg, "folder");
        if (hasFolderField) {
          if (msg.folder) {
            const targetFolder = findFolder(msg.folder);
            if (!targetFolder || targetFolder.workspace !== tab.workspace) return;
            tab.folder = msg.folder;
            tab.pinned = false;
          } else {
            delete tab.folder;
          }
        } else if (prevWorkspace !== tab.workspace) {
          delete tab.folder;
        }
        state.tabs.splice(tabIdx, 1);
        const wsPositions = [];
        for (let i = 0; i < state.tabs.length; i += 1) {
          if (state.tabs[i].workspace === tab.workspace) {
            wsPositions.push(i);
          }
        }
        const rawIndex = typeof msg.index === "number" ? msg.index : wsPositions.length;
        const targetIndex = clamp(rawIndex, 0, wsPositions.length);
        if (wsPositions.length === 0) {
          state.tabs.push(tab);
        } else if (targetIndex >= wsPositions.length) {
          state.tabs.splice(wsPositions[wsPositions.length - 1] + 1, 0, tab);
        } else {
          state.tabs.splice(wsPositions[targetIndex], 0, tab);
        }
        if (prevWorkspace !== tab.workspace && state.split && Array.isArray(state.split.tabIds) && state.split.tabIds.includes(tab.id)) {
          state.split = null;
        }
        if (state.activeTab === tab.id) {
          state.activeWorkspace = tab.workspace;
          tab.lastActive = Date.now();
          if (state.split && Array.isArray(state.split.tabIds) && !state.split.tabIds.includes(tab.id)) {
            state.split = null;
          }
        }
        scheduleStateEmit();
        break;
      }

      case "tab.mute": {
        const tab = findTab(msg.id);
        if (!tab) return;
        tab.muted = !tab.muted;
        scheduleStateEmit();
        break;
      }

      case "history.query": {
        const q = String(msg.text || "").toLowerCase();
        return [
          { url: "https://doc.rust-lang.org/book/", title: "The Rust Programming Language", time: Date.now() - 3600000 },
          { url: "https://developer.mozilla.org/en-US/docs/Web/CSS", title: "CSS: Cascading Style Sheets", time: Date.now() - 7200000 }
        ].filter((v) => !q || v.title.toLowerCase().includes(q) || v.url.includes(q)).slice(0, msg.limit || 300);
      }

      case "tab.find": {
        const found = msg.text ? 3 : 0;
        setTimeout(function () {
          window.__inertialEmit("findResult", { id: msg.id, count: found, active: found ? 1 : 0 });
        }, 0);
        break;
      }

      case "tab.pin": {
        const tab = findTab(msg.id);
        if (!tab) return;
        tab.pinned = Boolean(msg.pinned);
        if (tab.pinned) {
          delete tab.folder;
        }
        scheduleStateEmit();
        break;
      }

      case "tab.sleep": {
        const tab = findTab(msg.id);
        if (!tab) return;
        tab.sleep = "discarded";
        removeTabProc(tab.id);
        scheduleStateEmit();
        if (taskmgrSubscribed) emitTaskmgrNow();
        break;
      }

      case "tab.wake": {
        const tab = findTab(msg.id);
        if (!tab) return;
        tab.sleep = "live";
        tab.lastActive = Date.now();
        ensureTabProc(tab);
        scheduleStateEmit();
        if (taskmgrSubscribed) emitTaskmgrNow();
        break;
      }

      case "nav.go": {
        const tab = findTab(msg.id);
        if (!tab || typeof msg.url !== "string" || !msg.url.trim()) return;
        const url = normalizeUrl(msg.url);
        tab.url = url;
        tab.title = url === "inertial://taskmanager" ? "Task Manager" : deriveTitle(url);
        tab.favicon = faviconForUrl(url);
        tab.loading = false;
        tab.sleep = "live";
        tab.lastActive = Date.now();
        ensureTabProc(tab);
        scheduleStateEmit();
        break;
      }

      case "nav.back":
      case "nav.forward":
      case "nav.reload": {
        pulseTabLoad(msg.id);
        break;
      }

      case "workspace.switch": {
        switchWorkspace(msg.id);
        break;
      }

      case "workspace.next": {
        if (state.workspaces.length === 0) return;
        const idx = state.workspaces.findIndex(function (w) {
          return w.id === state.activeWorkspace;
        });
        const nextIdx = ((idx === -1 ? 0 : idx) + 1) % state.workspaces.length;
        switchWorkspace(state.workspaces[nextIdx].id);
        break;
      }

      case "workspace.prev": {
        if (state.workspaces.length === 0) return;
        const idx = state.workspaces.findIndex(function (w) {
          return w.id === state.activeWorkspace;
        });
        const prevIdx = ((idx === -1 ? 0 : idx) - 1 + state.workspaces.length) % state.workspaces.length;
        switchWorkspace(state.workspaces[prevIdx].id);
        break;
      }

      case "workspace.create": {
        const id = "ws-" + (nextWsId++);
        const incomingTheme = msg.theme && typeof msg.theme === "object" ? msg.theme : {};
        const theme = {
          accent: incomingTheme.accent || "#6d8cff",
          gradient: Array.isArray(incomingTheme.gradient) && incomingTheme.gradient.length >= 2
            ? incomingTheme.gradient.slice()
            : ["#171b2e", "#1f2544", "#2a1f3d"],
          grain: typeof incomingTheme.grain === "number" ? incomingTheme.grain : 0.2,
          mode: incomingTheme.mode || "dark"
        };
        state.workspaces.push({
          id: id,
          name: msg.name || "Workspace",
          icon: msg.icon || "globe",
          theme: theme
        });
        state.activeWorkspace = id;
        state.activeTab = null;
        state.split = null;
        state.glance = null;
        scheduleStateEmit();
        break;
      }

      case "workspace.update": {
        const ws = findWorkspace(msg.id);
        if (!ws) return;
        if (typeof msg.name === "string") ws.name = msg.name;
        if (typeof msg.icon === "string") ws.icon = msg.icon;
        if (msg.theme && typeof msg.theme === "object") {
          const merged = Object.assign({}, ws.theme, msg.theme);
          if (Array.isArray(msg.theme.gradient)) {
            merged.gradient = msg.theme.gradient.slice();
          }
          ws.theme = merged;
        }
        scheduleStateEmit();
        break;
      }

      case "workspace.delete": {
        if (state.workspaces.length <= 1) return;
        const wsIdx = state.workspaces.findIndex(function (w) {
          return w.id === msg.id;
        });
        if (wsIdx === -1) return;
        state.workspaces.splice(wsIdx, 1);
        state.folders = state.folders.filter(function (f) {
          return f.workspace !== msg.id;
        });
        const removedTabIds = new Set();
        state.tabs = state.tabs.filter(function (t) {
          if (t.workspace === msg.id) {
            removedTabIds.add(t.id);
            removeTabProc(t.id);
            return false;
          }
          return true;
        });
        if (state.split && Array.isArray(state.split.tabIds)) {
          const remaining = state.split.tabIds.filter(function (id) {
            return !removedTabIds.has(id);
          });
          if (remaining.length < 2) {
            state.split = null;
          } else {
            state.split.tabIds = remaining;
            state.split.ratios = remaining.map(function () {
              return 1 / remaining.length;
            });
          }
        }
        if (state.activeWorkspace === msg.id) {
          const fallback = state.workspaces[Math.max(0, wsIdx - 1)] || state.workspaces[0];
          switchWorkspace(fallback.id);
        } else {
          if (removedTabIds.has(state.activeTab)) {
            const recent = pickMostRecentTab(state.activeWorkspace);
            state.activeTab = recent ? recent.id : null;
          }
          scheduleStateEmit();
        }
        break;
      }

      case "essential.add": {
        const tab = findTab(msg.tabId);
        if (!tab) return;
        const exists = state.essentials.some(function (e) {
          return e.url === tab.url;
        });
        if (exists) return;
        state.essentials.push({
          id: "ess-" + (nextEssId++),
          url: tab.url,
          title: tab.title,
          favicon: tab.favicon
        });
        scheduleStateEmit();
        break;
      }

      case "essential.open": {
        const essential = state.essentials.find((e) => e.id === msg.id);
        if (!essential) return;
        const candidates = state.tabs.filter((t) => t.url === essential.url && t.workspace !== "agents" && findWorkspace(t.workspace));
        const tab = candidates.find((t) => t.workspace === state.activeWorkspace) || candidates[0];
        handleCommand(tab ? { cmd: "tab.activate", id: tab.id } : { cmd: "tab.new", url: essential.url });
        break;
      }

      case "essential.remove": {
        const before = state.essentials.length;
        state.essentials = state.essentials.filter(function (e) {
          return e.id !== msg.id;
        });
        if (state.essentials.length !== before) {
          scheduleStateEmit();
        }
        break;
      }

      case "folder.create": {
        const wsId = msg.workspace && findWorkspace(msg.workspace)
          ? msg.workspace
          : state.activeWorkspace;
        const folder = {
          id: "f-" + (nextFolderId++),
          workspace: wsId,
          name: msg.name || "New Folder",
          collapsed: false
        };
        if (msg.parent) {
          const parentFolder = findFolder(msg.parent);
          if (!parentFolder || parentFolder.workspace !== wsId || parentFolder.parent) return;
          folder.parent = msg.parent;
        }
        state.folders.push(folder);
        scheduleStateEmit();
        break;
      }

      case "folder.update": {
        const folder = findFolder(msg.id);
        if (!folder) return;
        if (Object.prototype.hasOwnProperty.call(msg, "parent")) {
          if (msg.parent === null) {
            delete folder.parent;
          } else if (typeof msg.parent === "string") {
            const parentFolder = findFolder(msg.parent);
            const hasChildren = state.folders.some(function (f) {
              return f.parent === folder.id;
            });
            if (
              !parentFolder ||
              parentFolder.id === folder.id ||
              parentFolder.workspace !== folder.workspace ||
              parentFolder.parent ||
              hasChildren
            ) {
              return;
            }
            folder.parent = msg.parent;
          } else {
            return;
          }
        }
        if (typeof msg.name === "string") folder.name = msg.name;
        if (typeof msg.collapsed === "boolean") folder.collapsed = msg.collapsed;
        scheduleStateEmit();
        break;
      }

      case "folder.delete": {
        const toDelete = new Set([msg.id]);
        for (let i = 0; i < state.folders.length; i += 1) {
          if (state.folders[i].parent === msg.id) {
            toDelete.add(state.folders[i].id);
          }
        }
        state.folders = state.folders.filter(function (f) {
          return !toDelete.has(f.id);
        });
        for (let i = 0; i < state.tabs.length; i += 1) {
          if (state.tabs[i].folder && toDelete.has(state.tabs[i].folder)) {
            delete state.tabs[i].folder;
          }
        }
        scheduleStateEmit();
        break;
      }

      case "split.open": {
        if (!Array.isArray(msg.tabIds)) return;
        const seen = new Set();
        const valid = [];
        for (let i = 0; i < msg.tabIds.length && valid.length < 4; i += 1) {
          const id = msg.tabIds[i];
          if (!seen.has(id) && findTab(id)) {
            seen.add(id);
            valid.push(id);
          }
        }
        if (valid.length < 2) return;
        state.split = {
          tabIds: valid,
          layout: msg.layout || "row",
          ratios: valid.map(function () {
            return 1 / valid.length;
          })
        };
        for (let i = 0; i < valid.length; i += 1) {
          const t = findTab(valid[i]);
          if (t) {
            t.sleep = "live";
            t.lastActive = Date.now();
            ensureTabProc(t);
          }
        }
        scheduleStateEmit();
        break;
      }

      case "split.close": {
        state.split = null;
        scheduleStateEmit();
        break;
      }

      case "split.resize": {
        if (!state.split || !Array.isArray(msg.ratios)) return;
        if (msg.ratios.length !== state.split.tabIds.length) return;
        state.split.ratios = msg.ratios.map(function (r) {
          return Number(r);
        });
        scheduleStateEmit();
        break;
      }

      case "glance.open": {
        if (typeof msg.url !== "string" || !msg.url.trim()) return;
        const url = normalizeUrl(msg.url);
        state.glance = {
          url: url,
          title: deriveTitle(url)
        };
        scheduleStateEmit();
        break;
      }

      case "glance.close": {
        state.glance = null;
        scheduleStateEmit();
        break;
      }

      case "glance.expand": {
        if (!state.glance) return;
        const tab = {
          id: "t-" + (nextTabId++),
          workspace: state.activeWorkspace,
          pinned: false,
          url: state.glance.url,
          title: state.glance.title,
          favicon: faviconForUrl(state.glance.url),
          loading: false,
          audible: false,
          muted: false,
          sleep: "live",
          lastActive: Date.now()
        };
        state.tabs.push(tab);
        state.activeTab = tab.id;
        state.glance = null;
        ensureTabProc(tab);
        scheduleStateEmit();
        break;
      }

      case "compact.toggle": {
        state.compact = !state.compact;
        scheduleStateEmit();
        break;
      }

      case "mods.list": {
        emitModsAsync();
        break;
      }

      case "mods.toggle": {
        for (let i = 0; i < mods.length; i += 1) {
          if (mods[i].file === msg.file) {
            mods[i].enabled = Boolean(msg.enabled);
            break;
          }
        }
        emitModsAsync();
        break;
      }

      case "settings.set": {
        if (typeof msg.key === "string") {
          state.settings[msg.key] = msg.value;
          scheduleStateEmit();
        }
        break;
      }

      case "agent.toggle": {
        state.agentEnabled = Boolean(msg.enabled);
        scheduleStateEmit();
        break;
      }

      case "taskmgr.subscribe": {
        if (msg.on) {
          taskmgrSubscribed = true;
          if (taskmgrInterval !== null) clearInterval(taskmgrInterval);
          emitTaskmgrNow();
          taskmgrInterval = setInterval(function () {
            tickTaskManager();
            if (taskmgrSubscribed) {
              window.__inertialEmit("taskmgr", buildTaskSnapshot());
            }
          }, 1000);
        } else {
          taskmgrSubscribed = false;
          if (taskmgrInterval !== null) {
            clearInterval(taskmgrInterval);
            taskmgrInterval = null;
          }
        }
        break;
      }

      case "taskmgr.kill": {
        const targetPid = Number(msg.pid);
        let killedTabId = null;

        const baseIdx = baseProcs.findIndex(function (p) {
          return p.pid === targetPid;
        });
        if (baseIdx !== -1) {
          baseProcs.splice(baseIdx, 1);
        } else {
          tabProcs.forEach(function (proc, tabId) {
            if (proc.pid === targetPid) {
              killedTabId = tabId;
            }
          });
          if (killedTabId !== null) {
            closeTabById(killedTabId);
            scheduleStateEmit();
          }
        }

        if (taskmgrSubscribed) {
          emitTaskmgrNow();
        }
        break;
      }

      case "ui.layout": {
        lastLayout = clone(msg);
        void lastLayout;
        break;
      }

      default:
        break;
    }
  }

  window.inertial = {
    send: function (msg) {
      return Promise.resolve(handleCommand(msg));
    },
    on: function (event, handler) {
      if (typeof handler !== "function") {
        return function () {};
      }
      let set = listeners.get(event);
      if (!set) {
        set = new Set();
        listeners.set(event, set);
      }
      set.add(handler);

      if (booted) {
        if (event === "state") {
          setTimeout(function () {
            if (set.has(handler)) handler(clone(state));
          }, 0);
        } else if (event === "power") {
          setTimeout(function () {
            if (set.has(handler)) handler(clone(powerState));
          }, 0);
        } else if (event === "mods") {
          setTimeout(function () {
            if (set.has(handler)) handler(clone(mods));
          }, 0);
        }
      }

      return function () {
        set.delete(handler);
      };
    }
  };

  setTimeout(function () {
    booted = true;
    window.__inertialEmit("state", state);
    window.__inertialEmit("power", powerState);
    window.__inertialEmit("mods", mods);
  }, 10);
})();
