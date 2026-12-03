## Inertial Browser Control

When you need to read, test, or interact with web pages in Inertial, drive it through the `inertial` CLI rather than launching a separate browser. Output is compact text by default (pass `--json` for JSON).

### Operating rules

- Open an isolated agent tab first with `inertial open URL`. This creates an agent-owned window in the hidden `Agents` workspace, never steals focus, and is exempt from sleeping. Capture the printed tab ID and pass `--tab ID` to every follow-up command.
- Prefer `inertial see --tab ID` over screenshots. Use `inertial see --tab ID --interactive` to get numbered elements (`[n] role "label"`), then interact with `inertial click N --tab ID` and `inertial type N "text" --tab ID`.
- Use `inertial shot` only when visual layout truly matters.
- Always clean up when done with `inertial close --tab ID` (or `inertial close --all-agent`).
- Report back briefly to the user with what you found or did.
- If the agent pipe is unavailable, tell the user to enable agent control in Inertial's sidebar menu or settings. Do not try to work around it.

### Command reference

- `inertial see [--tab ID]` — print URL, title, and readable text of the active (or given) tab, trimmed to `--max-chars` (default `6000`); `--interactive` lists clickable/editable elements as `[n] role "label"`.
- `inertial tabs` — one line per tab: `id  workspace  sleep  title  url`.
- `inertial open URL [--new-window]` — create an agent-owned window in the hidden `Agents` workspace and print its tab ID.
- `inertial click N | type N "text" | key "Enter" | scroll dy | goto URL | eval JS | wait-for SELECTOR` — act on a tab (`--tab`).
- `inertial shot [--tab] [-o file.png]` — screenshot on demand only.
- `inertial cdp METHOD JSON` — raw Chrome DevTools Protocol passthrough (`CefBrowserHost::SendDevToolsMessage`).
- `inertial close [--tab ID | --all-agent]` — close one tab or all agent-owned tabs.
- Global flags: `--json` for JSON output, `--max-chars` (default `6000`) for `see`.
