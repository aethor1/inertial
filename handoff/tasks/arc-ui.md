# Task: Arc-style visual rebuild of the Inertial browser UI (STATE task 12)

Workdir: C:\Users\azmel\inertial-arc (git worktree, branch `arc-ui`). Read SPEC.md (Layout, UI bridge protocol, Animations) and every file in ui/ before changing anything.

The browser chrome is plain HTML/CSS/ES modules in ui/ (no framework, no build step) rendered in its own CEF view; the web page is a separate native view placed at the `contentRect` the UI reports via `ui.layout` (ui/app.js). `ui/mock.js` fakes the core so ui/index.html runs standalone in any browser.

## Goal
Restyle and re-lay-out the browser chrome so it feels like the Arc browser's layout, while staying an original work:
- Everything lives in the left sidebar; there is no separate top toolbar row. At the top of the sidebar: window/nav controls (back, forward, reload) and a compact URL/search field showing the current host; clicking it (or Ctrl+L) opens a centered command-bar overlay for typing a URL or search, also used for Ctrl+T new tab.
- Below: Essentials as a grid of larger rounded favicon tiles, then pinned tabs, folders, a subtle divider, then regular tabs; "+ New Tab" row; workspace (space) switcher icons at the very bottom with the mods / task manager / settings buttons.
- The workspace theme gradient tints the sidebar/window background.
- IMPORTANT (owner's rule): NO frame, border, inset margin, rounded card or shadow around the web content. The `contentRect` must be flush with the window's top, right and bottom edges and the sidebar's right edge.
- Compact mode, split view, glance, mods panel, settings, menus, task manager page and every existing feature and keyboard shortcut must keep working.

## Rules
- Original CSS only. Icons: Lucide-style SVG paths in ui/icons.js (Lucide is ISC licensed). Do NOT use any Arc assets, logos, fonts, sounds, or the name "Arc" anywhere in the product or code.
- Do not change the bridge protocol (commands/events in SPEC.md). Do not edit crates/, ui/bridge.js, or the logic of ui/pages/*.js (another lane is wiring those); you may adjust shared styles they use in ui/style.css as long as ui/pages/*.html still look right.
- Animations: only transform and opacity, 120-160 ms, cubic-bezier(.2,.8,.2,1); disabled under prefers-reduced-motion and body.battery-saver.
- Accessible: keep aria labels, focus outlines and keyboard navigation.
- NO code comments at all. Only allowed form: `/* shortcut: <limit>, <when to upgrade> */`.
- Do not commit or push. Do not kill processes you did not start; stop any server you start.

## Verification
- Serve ui/ with a static server you start (e.g. `python -m http.server` in ui/), open index.html with the mock in a headless browser, check there are no console errors, and save screenshots of: default state, command bar open, compact mode with sidebar overlay, split view, settings panel, light and dark workspace themes to C:\Users\azmel\inertial-arc\handoff-shots\ (create it). Stop the server afterwards.
- Also open ui/pages/newtab.html and ui/taskmanager.html with the mock and confirm they still render.
Final message: summary of the new layout, list of screenshots, anything you could not keep working.
