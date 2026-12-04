import { createIcon } from "./icons.js";

let activeMenu = null;
let returnFocusEl = null;
let activeAnchorEl = null;

let holesObserver = null;

function getMenuRoot() {
  return document.getElementById("menu-root");
}

function reportMenuHoles() {
  const root = getMenuRoot();
  const rects = [];
  if (root && !root.hidden) {
    for (const panel of root.querySelectorAll(".menu-panel")) {
      const r = panel.getBoundingClientRect();
      if (r.width && r.height) {
        rects.push({ x: r.left - 14, y: r.top - 10, width: r.width + 28, height: r.height + 28, radius: 16 });
      }
    }
  }
  window.dispatchEvent(new CustomEvent("inertial:holes", { detail: { source: "menu", rects } }));
}

function watchMenuHoles(root) {
  if (holesObserver) return;
  holesObserver = new MutationObserver(() => requestAnimationFrame(reportMenuHoles));
  holesObserver.observe(root, { childList: true, attributes: true, attributeFilter: ["hidden", "style"], subtree: true });
}

export function closeMenu(restoreFocus = false) {
  const root = getMenuRoot();
  if (root) {
    root.textContent = "";
    root.hidden = true;
  }
  if (activeMenu) {
    document.removeEventListener("pointerdown", onOutsidePointer, true);
    document.removeEventListener("keydown", onMenuKeydown, true);
    window.removeEventListener("blur", onWindowBlur);
    window.removeEventListener("resize", onWindowBlur);
    activeMenu = null;
  }
  if (activeAnchorEl && activeAnchorEl.getAttribute("aria-haspopup") === "menu") {
    activeAnchorEl.setAttribute("aria-expanded", "false");
  }
  activeAnchorEl = null;
  if (restoreFocus && returnFocusEl && returnFocusEl.isConnected) {
    returnFocusEl.focus();
  }
  returnFocusEl = null;
}

function onWindowBlur() {
  closeMenu(false);
}

function onOutsidePointer(ev) {
  const root = getMenuRoot();
  if (!root || !root.contains(ev.target)) {
    closeMenu(false);
  }
}

function focusablesIn(container) {
  return Array.from(container.querySelectorAll(":scope > button.menu-item:not(:disabled)"));
}

function onMenuKeydown(ev) {
  if (!activeMenu) return;
  if (ev.key === "Escape") {
    ev.preventDefault();
    ev.stopPropagation();
    closeMenu(true);
    return;
  }
  if (ev.key === "Tab") {
    closeMenu(false);
    return;
  }
  const focused = document.activeElement;
  const panel = focused?.closest?.(".menu-panel") || activeMenu;
  const items = focusablesIn(panel);
  if (!items.length) return;
  const idx = items.indexOf(focused);
  if (ev.key === "ArrowDown") {
    ev.preventDefault();
    items[(idx + 1 + items.length) % items.length].focus();
  } else if (ev.key === "ArrowUp") {
    ev.preventDefault();
    items[(idx - 1 + items.length) % items.length].focus();
  } else if (ev.key === "Home") {
    ev.preventDefault();
    items[0].focus();
  } else if (ev.key === "End") {
    ev.preventDefault();
    items[items.length - 1].focus();
  } else if (ev.key === "ArrowRight") {
    if (focused?.dataset?.hasSubmenu === "true") {
      ev.preventDefault();
      focused.click();
    }
  } else if (ev.key === "ArrowLeft" && panel !== activeMenu) {
    ev.preventDefault();
    const opener = panel._opener;
    panel.remove();
    if (opener) {
      opener.setAttribute("aria-expanded", "false");
      opener.focus();
    }
  }
}

function buildPanel(items, isSubmenu = false) {
  const panel = document.createElement("div");
  panel.className = isSubmenu ? "menu-panel menu-submenu" : "menu-panel";
  panel.setAttribute("role", "menu");

  let openSub = null;
  const clearSub = () => {
    if (openSub) {
      if (openSub._opener) {
        openSub._opener.setAttribute("aria-expanded", "false");
      }
      openSub.remove();
      openSub = null;
    }
  };

  for (const item of items) {
    if (!item) continue;
    if (item.separator) {
      const sep = document.createElement("div");
      sep.className = "menu-sep";
      sep.setAttribute("role", "separator");
      panel.appendChild(sep);
      continue;
    }
    if (item.header) {
      const hdr = document.createElement("div");
      hdr.className = "menu-header";
      hdr.textContent = item.header;
      panel.appendChild(hdr);
      continue;
    }

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "menu-item";
    btn.setAttribute("role", item.checked !== undefined ? "menuitemcheckbox" : "menuitem");
    if (item.checked !== undefined) {
      btn.setAttribute("aria-checked", String(Boolean(item.checked)));
    }
    if (item.danger) btn.classList.add("danger");
    if (item.disabled) btn.disabled = true;

    const iconWrap = document.createElement("span");
    iconWrap.className = "menu-item-icon";
    if (item.checked) {
      iconWrap.appendChild(createIcon("check"));
    } else if (item.icon) {
      iconWrap.appendChild(createIcon(item.icon));
    }
    btn.appendChild(iconWrap);

    const label = document.createElement("span");
    label.className = "menu-item-label";
    label.textContent = item.label;
    btn.appendChild(label);

    if (item.children && item.children.length) {
      btn.dataset.hasSubmenu = "true";
      btn.setAttribute("aria-haspopup", "menu");
      btn.setAttribute("aria-expanded", "false");
      const arrow = document.createElement("span");
      arrow.className = "menu-item-arrow";
      arrow.appendChild(createIcon("chevronRight"));
      btn.appendChild(arrow);

      const openSubmenu = (focusFirst) => {
        clearSub();
        const sub = buildPanel(item.children, true);
        sub._opener = btn;
        btn.setAttribute("aria-expanded", "true");
        const root = getMenuRoot();
        root.appendChild(sub);
        const rect = btn.getBoundingClientRect();
        const subRect = sub.getBoundingClientRect();
        let left = rect.right + 4;
        if (left + subRect.width > window.innerWidth - 8) {
          left = Math.max(8, rect.left - subRect.width - 4);
        }
        let top = rect.top - 4;
        if (top + subRect.height > window.innerHeight - 8) {
          top = Math.max(8, window.innerHeight - subRect.height - 8);
        }
        sub.style.left = `${left}px`;
        sub.style.top = `${top}px`;
        openSub = sub;
        if (focusFirst) {
          const subItems = focusablesIn(sub);
          if (subItems[0]) subItems[0].focus();
        }
      };

      btn.addEventListener("pointerenter", () => openSubmenu(false));
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        openSubmenu(true);
      });
    } else {
      if (item.shortcut) {
        const sc = document.createElement("span");
        sc.className = "menu-item-shortcut";
        sc.textContent = item.shortcut;
        btn.appendChild(sc);
      }
      btn.addEventListener("pointerenter", clearSub);
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const fn = item.action;
        closeMenu(false);
        if (fn) fn();
      });
    }

    panel.appendChild(btn);
  }

  return panel;
}

export function openMenu(items, x, y, anchorEl = null) {
  closeMenu(false);
  const root = getMenuRoot();
  if (!root) return;
  returnFocusEl = anchorEl || document.activeElement;
  activeAnchorEl = anchorEl || null;
  if (activeAnchorEl && activeAnchorEl.getAttribute("aria-haspopup") === "menu") {
    activeAnchorEl.setAttribute("aria-expanded", "true");
  }

  watchMenuHoles(root);
  const panel = buildPanel(items, false);
  root.hidden = false;
  root.appendChild(panel);

  const rect = panel.getBoundingClientRect();
  const pad = 8;
  const left = Math.min(Math.max(pad, x), Math.max(pad, window.innerWidth - rect.width - pad));
  const top = Math.min(Math.max(pad, y), Math.max(pad, window.innerHeight - rect.height - pad));
  panel.style.left = `${left}px`;
  panel.style.top = `${top}px`;

  activeMenu = panel;
  document.addEventListener("pointerdown", onOutsidePointer, true);
  document.addEventListener("keydown", onMenuKeydown, true);
  window.addEventListener("blur", onWindowBlur);
  window.addEventListener("resize", onWindowBlur);

  const first = focusablesIn(panel)[0];
  if (first) first.focus();
}
