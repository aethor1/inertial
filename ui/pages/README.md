# Inertial Built-in Pages (`ui/pages/`)

Standalone HTML/CSS/ES-module pages loaded inside browser tabs. All pages include `../style.css`, `./pages.css`, `../mock.js`, and `./common.js`.

## Pages

- `newtab.html` — Workspace-themed start page with search/URL bar, Essentials tiles, and up to 8 recent workspace tabs.
- `sleeping.html?url=&title=&favicon=&shot=&id=` — Discarded-tab placeholder with optional blurred snapshot (`shot`), Restore button, and one-shot auto-wake on focus/visibility (also on load if the page is already visible and focused). The core should always pass `id`; without it the page falls back to `state.activeTab`.
- `error.html?code=&url=&id=` — Error page supporting `offline` (`-106`), `dns` (`-105`, `-137`), `cert` (`-200..-299`), `crash`, and default `unknown`, plus Retry action. `id` is optional (falls back to `state.activeTab`).
- `extensions.html` — Lists installed extensions with enable/disable toggle, remove, Load unpacked, and Import from Chrome actions.
- `agents.html` — Agent control status switch, named pipe display, active agent windows, and last 50 CLI commands newest first.

## New Bridge Commands & Events for Core Integration

Pages query initial data via `request(cmd, args, eventName)` (resolves from either a `send()` Promise reply or the matching emitted event) and also stay subscribed to subsequent events.

### Extensions
- Command `extensions.list` -> reply and/or emit `'extensions'` event with:
  `[{ id, name, version, enabled, icon, path }]`
- Command `extensions.toggle` `{ id, enabled }` -> toggle extension state and emit updated `'extensions'` list.
- Command `extensions.remove` `{ id }` -> uninstall extension and emit updated `'extensions'` list.
- Command `extensions.loadUnpacked` -> open folder picker, load unpacked extension, emit `'extensions'`.
- Command `extensions.import` -> import extensions from Chrome profile, emit `'extensions'`.

### Agent Control
- Command `agent.status` -> reply and/or emit `'agent'` event with:
  `{ enabled, pipe, windows: [{ tabId, title, url }], commands: [{ ts, cmd, tab?, ok? }] }`
- Existing command `agent.toggle` `{ enabled }` (also mirrored via `state.agentEnabled`).
