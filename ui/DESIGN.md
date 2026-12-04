# Inertial "Space" UI

Arc/Zen-style browser shell with an original space theme: deep navy backdrop, white spray-painted stars (`ui/assets/stars-*.svg`), and a per-workspace nebula tint (the Arc-style gradient, kept subtle so the base stays navy).

## Principles
- Everything below must stay ultra-light at idle: no animation runs unless the user is doing something. Animate only `transform` and `opacity`. Use the `--dur-*` and `--ease-*` tokens; they drop to 0 under `prefers-reduced-motion`.
- `backdrop-filter` only on transient overlays (command bar, menus, dialogs), never on persistent chrome.
- Colors, radii and motion come from `ui/theme.css`. Do not hardcode new colors; ask the sidebar lane for a token instead.
- Original design: our own icons and layout details, no logos or assets from other browsers.

## Layout
- No native title bar. The window is frameless and keeps Windows 11 rounded corners, shadow, resize edges and snap.
- A thin `#drag-sliver` (`--sliver-height`) runs across the top of the content area; dragging it moves the window, double-click maximizes.
- Web content is a floating card: inset by `--card-gap` from the window edges and the sidebar, corners rounded by `--card-radius`. Split view panes are separate cards with `--card-gap` between them.
- The URL lives in the sidebar. Pinned favorites (Essentials) are an icon grid at the top of the sidebar; workspace switcher icons sit at the bottom.
- Compact mode hides the sidebar; hovering the left edge slides it out over the page.
- New tab and URL entry use the command bar (animated popup), not a page.

## Contracts between lanes
1. **Holes.** Content views are native child windows drawn above the shell, so anything the shell must show over a page (command bar, compact sidebar, menus, dialogs) needs a hole cut in the page's window region. Any UI code requests one with:
   `window.dispatchEvent(new CustomEvent("inertial:holes", { detail: { source: "palette", rects: [{ x, y, width, height, radius }] } }))`
   CSS pixels, viewport coordinates. An empty `rects` array clears that source. The layout code merges all sources and sends `holes` in `ui.layout`; native code subtracts them (with rounded corners) from every visible content view. Pages stay visible around a hole; they are no longer hidden while an overlay is open.
2. **Dragging.** Any element with class `drag-region` is a window caption (drag to move, double-click to maximize, Aero snap). Interactive children inside it get class `no-drag`.
3. **Window controls.** Bridge commands `window.minimize`, `window.toggleMaximize`, `window.close` (shell only). The shell receives event `window` with `{ maximized, focused }`. Buttons are `#btn-win-min`, `#btn-win-max`, `#btn-win-close` in the sidebar top row; the layout code reports `#btn-win-max`'s rect as `maxButtonRect` in `ui.layout` so hovering it opens Windows snap layouts.
4. **Workspace colors.** `app.js` sets `--ws-a`, `--ws-b`, `--ws-c` (and `--accent`) on `:root` from the active workspace theme. Anything with class `space-backdrop` picks them up.

## Lanes and file ownership
| Lane | Owner | Files |
|---|---|---|
| Native chrome | Codex | `crates/**`, `ui/chrome.css`, `#drag-sliver`, layout code in `ui/app.js` (contentRect, splitRects, glanceRect, holes, compact hotzone/peek), and moving compact/split/glance/content-region rules out of `ui/style.css` into `ui/chrome.css` |
| Command bar + pages | Gemini | `ui/palette.css`, `ui/panels.js` from the top through `openPalette` (shared overlay open/close animation lives here too), `ui/pages/**`, `ui/taskmanager.*`, and moving `.palette-*` / `.overlay-*` rules out of `ui/style.css` into `ui/palette.css` |
| Foundation + sidebar | Claude | `ui/theme.css`, `ui/assets/**`, `ui/style.css` (everything else), `ui/index.html`, sidebar rendering in `ui/app.js`, `ui/menu.js`, `ui/icons.js`, `ui/panels.js` from `openSettings` down, integration and review |

`ui/mock.js` is shared: add handlers in small separate blocks so merges stay clean. Never edit another lane's files beyond the moves listed above.
