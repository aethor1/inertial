const ICONS = {
  back: '<path d="M10.5 3.5L6 8l4.5 4.5"/>',
  forward: '<path d="M5.5 3.5L10 8l-4.5 4.5"/>',
  reload: '<path d="M13 8a5 5 0 1 1-1.4-3.5M13 2.5v2.8h-2.8"/>',
  plus: '<path d="M8 3.2v9.6M3.2 8h9.6"/>',
  close: '<path d="M4.2 4.2l7.6 7.6M11.8 4.2l-7.6 7.6"/>',
  chevronRight: '<path d="M6 3.8L10.2 8 6 12.2"/>',
  chevronDown: '<path d="M3.8 6L8 10.2 12.2 6"/>',
  more: '<circle cx="3.5" cy="8" r="1.1" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1.1" fill="currentColor" stroke="none"/><circle cx="12.5" cy="8" r="1.1" fill="currentColor" stroke="none"/>',
  sidebar: '<rect x="2" y="2.8" width="12" height="10.4" rx="2"/><path d="M6 2.8v10.4"/>',
  splitRow: '<rect x="2" y="2.8" width="12" height="10.4" rx="2"/><path d="M8 2.8v10.4"/>',
  splitCol: '<rect x="2" y="2.8" width="12" height="10.4" rx="2"/><path d="M2 8h12"/>',
  splitGrid: '<rect x="2" y="2.8" width="12" height="10.4" rx="2"/><path d="M8 2.8v10.4M2 8h12"/>',
  expand: '<path d="M9.8 2.5h3.7v3.7M13.5 2.5L9 7M6.2 13.5H2.5V9.8M2.5 13.5L7 9"/>',
  settings: '<circle cx="8" cy="8" r="2.2"/><path d="M8 2v1.5M8 12.5V14M2 8h1.5M12.5 8H14M3.7 3.7l1.1 1.1M11.2 11.2l1.1 1.1M12.3 3.7l-1.1 1.1M4.8 11.2l-1.1 1.1"/>',
  mods: '<path d="M5.5 2.5h5l3 5.5-3 5.5h-5L2.5 8l3-5.5z"/><circle cx="8" cy="8" r="1.8"/>',
  activity: '<path d="M1.8 8.5h2.6l1.7-4.5 2.6 8 1.8-3.5h3.7"/>',
  folder: '<path d="M2.2 4.5a1.5 1.5 0 0 1 1.5-1.5h2.7l1.3 1.5h4.6a1.5 1.5 0 0 1 1.5 1.5v5.5a1.5 1.5 0 0 1-1.5 1.5H3.7a1.5 1.5 0 0 1-1.5-1.5V4.5z"/>',
  folderOpen: '<path d="M2.2 4.5a1.5 1.5 0 0 1 1.5-1.5h2.6l1.3 1.5h4.2a1.3 1.3 0 0 1 1.3 1.3v.9H3.5L2.2 11.5V4.5z"/><path d="M3.4 6.7h10.4l-1.3 5.1a1.2 1.2 0 0 1-1.2.9H3.4a1.2 1.2 0 0 1-1.2-1.5l1.2-4.5z"/>',
  pin: '<path d="M9.8 2.5l3.7 3.7-2.6 2.6-.7 3-2.9-2.9-3.8 3.6 3.6-3.8L4.2 5.8l3-.7 2.6-2.6z"/>',
  volume: '<path d="M2.5 6.2h2.4l3.1-2.7v9L4.9 9.8H2.5V6.2z"/><path d="M10.4 5.5a3.5 3.5 0 0 1 0 5M12.2 3.8a5.8 5.8 0 0 1 0 8.4"/>',
  muted: '<path d="M2.5 6.2h2.4l3.1-2.7v9L4.9 9.8H2.5V6.2z"/><path d="M10.4 6.2l3.6 3.6M14 6.2l-3.6 3.6"/>',
  snowflake: '<path d="M8 2v12M2.8 5l10.4 6M13.2 5L2.8 11M6.4 3.2L8 4.8l1.6-1.6M6.4 12.8L8 11.2l1.6 1.6"/>',
  moon: '<path d="M12.6 9.8A5.2 5.2 0 0 1 6.2 3.4a5.4 5.4 0 1 0 6.4 6.4z"/>',
  sun: '<circle cx="8" cy="8" r="2.8"/><path d="M8 1.8v1.5M8 12.7v1.5M1.8 8h1.5M12.7 8h1.5M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1"/>',
  bot: '<rect x="2.5" y="4.5" width="11" height="8.5" rx="2.2"/><path d="M8 2v2.5M6 8.5h.1M10 8.5h.1M6 11h4"/>',
  search: '<circle cx="7.2" cy="7.2" r="4.4"/><path d="M10.5 10.5L13.8 13.8"/>',
  trash: '<path d="M3.2 4.5h9.6M6 4.5V3a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.5M4.5 4.5l.7 8.5a1.2 1.2 0 0 0 1.2 1h3.2a1.2 1.2 0 0 0 1.2-1l.7-8.5"/>',
  edit: '<path d="M10.8 2.6l2.6 2.6-7.6 7.6-3.2.6.6-3.2 7.6-7.6z"/>',
  star: '<path d="M8 2.2l1.8 3.6 4 .6-2.9 2.8.7 4L8 11.3 4.4 13.2l.7-4-2.9-2.8 4-.6L8 2.2z"/>',
  check: '<path d="M3.2 8.4l3 3 6.6-6.8"/>',
  home: '<path d="M2.5 7.4L8 2.6l5.5 4.8v5.6a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1V7.4z"/><path d="M6.2 14V9.5h3.6V14"/>',
  book: '<path d="M3 3.2h4.2A1.8 1.8 0 0 1 9 5v8.2H3.8A1.3 1.3 0 0 1 2.5 12V3.7a.5.5 0 0 1 .5-.5z"/><path d="M13 3.2H8.8A1.8 1.8 0 0 0 7 5v8.2h5.2a1.3 1.3 0 0 0 1.3-1.2V3.7a.5.5 0 0 0-.5-.5z"/>',
  code: '<path d="M5.6 4.4L2.2 8l3.4 3.6M10.4 4.4L13.8 8l-3.4 3.6M9.2 3L6.8 13"/>',
  sparkles: '<path d="M8 2l1.2 3.8L13 7l-3.8 1.2L8 12l-1.2-3.8L3 7l3.8-1.2L8 2zM12.8 10.8l.5 1.4 1.4.5-1.4.5-.5 1.4-.5-1.4-1.4-.5 1.4-.5.5-1.4z"/>',
  briefcase: '<rect x="2" y="5" width="12" height="8.2" rx="1.6"/><path d="M5.6 5V3.6A1.1 1.1 0 0 1 6.7 2.5h2.6a1.1 1.1 0 0 1 1.1 1.1V5"/>',
  globe: '<circle cx="8" cy="8" r="5.6"/><path d="M2.6 8h10.8M8 2.4c1.6 1.6 2.3 3.5 2.3 5.6S9.6 12 8 13.6C6.4 12 5.7 10.1 5.7 8S6.4 4 8 2.4z"/>',
  music: '<path d="M6.2 11.6V4.2l6.6-1.4v7.4"/><circle cx="4.6" cy="11.8" r="1.6"/><circle cx="11.2" cy="10.4" r="1.6"/>',
  flame: '<path d="M8.3 2.2c.3 2.3 3.2 3.4 3.2 6.6a3.7 3.7 0 1 1-7.4 0c0-1.6.8-3 1.8-4 .2 1.2.9 1.8 1.5 1.9-.2-1.6.2-3.3.9-4.5z"/>',
  layers: '<path d="M8 2.4l5.6 3.1L8 8.6 2.4 5.5 8 2.4z"/><path d="M2.4 8.4L8 11.5l5.6-3.1M2.4 11.2L8 14.3l5.6-3.1"/>',
  eye: '<path d="M2 8s2.3-4 6-4 6 4 6 4-2.3 4-6 4-6-4-6-4z"/><circle cx="8" cy="8" r="1.8"/>'
};

export const WORKSPACE_ICONS = [
  "home",
  "book",
  "code",
  "sparkles",
  "briefcase",
  "globe",
  "music",
  "flame",
  "layers"
];

export function svgMarkup(name, className = "") {
  const path = ICONS[name] || ICONS.globe;
  const cls = className ? ` class="icon ${className}"` : ' class="icon"';
  return `<svg${cls} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
}

export function createIcon(name, className = "") {
  const tpl = document.createElement("template");
  tpl.innerHTML = svgMarkup(name, className);
  return tpl.content.firstElementChild;
}

export function fallbackLetter(title, url) {
  const cleanTitle = (title || "").trim();
  const m1 = cleanTitle.match(/[A-Za-z0-9]/);
  if (m1) return m1[0].toUpperCase();
  try {
    const host = new URL(url || "").hostname.replace(/^www\./, "");
    const m2 = host.match(/[A-Za-z0-9]/);
    if (m2) return m2[0].toUpperCase();
  } catch {}
  return "•";
}

export function createFavicon(faviconUrl, title, url, className = "favicon") {
  const wrap = document.createElement("span");
  wrap.className = className;
  const makeFallback = () => {
    wrap.textContent = "";
    const tile = document.createElement("span");
    tile.className = "favicon-letter";
    tile.textContent = fallbackLetter(title, url);
    wrap.appendChild(tile);
  };
  if (!faviconUrl) {
    makeFallback();
    return wrap;
  }
  const img = document.createElement("img");
  img.alt = "";
  img.decoding = "async";
  img.referrerPolicy = "no-referrer";
  img.src = faviconUrl;
  img.addEventListener("error", makeFallback, { once: true });
  wrap.appendChild(img);
  return wrap;
}
