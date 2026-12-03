---
name: inertial-browser
description: Use when controlling or reading the Inertial browser from the terminal via the inertial CLI.
---

# Inertial Browser Control

Control the running Inertial browser through the `inertial` CLI. It talks to Inertial over a local Windows named pipe with compact text output so you spend minimal tokens.

## Workflow

1. Open your own tab before interacting with a page:
   ```
   inertial open https://example.com
   ```
   `open` creates an agent-owned window in the hidden `Agents` workspace, never steals focus, and is exempt from tab sleeping. It prints the new tab ID.
2. Pass `--tab ID` to every tab command (`see`, `click`, `type`, `key`, `scroll`, `goto`, `eval`, `wait-for`, `shot`, `close`) so you do not disturb the user's active tab.
3. Prefer `inertial see` over screenshots:
   - Run `inertial see --tab ID` to read the URL, title, and readable page text (trimmed to 6000 chars by default).
   - Run `inertial see --tab ID --interactive` to list clickable and editable elements as `[n] role "label"`, then target elements by index with `inertial click N --tab ID` or `inertial type N "text" --tab ID`.
4. Use `inertial shot` only when visual layout, rendering, or images truly matter.
5. Always close your tabs when finished:
   ```
   inertial close --tab ID
   ```
   Or close every agent-owned tab at once with `inertial close --all-agent`.
6. Report the result back to the user briefly.

## When the pipe is unavailable

If `inertial` reports that the agent pipe is unavailable or cannot connect, stop and tell the user to enable agent control in Inertial's sidebar menu or settings. Do not try to work around it, launch another browser, or bypass the pipe.

## Command reference

Output is compact text by default. Pass `--json` for JSON output.

| Command | Description |
|---|---|
| `inertial see [--tab ID] [--max-chars N] [--interactive]` | Print URL, title, and readable text of the active or given tab, trimmed to `--max-chars` (default `6000`). `--interactive` lists clickable and editable elements as `[n] role "label"`. |
| `inertial tabs` | List open tabs, one per line: `id  workspace  sleep  title  url`. |
| `inertial open URL [--new-window]` | Create an agent-owned window in the hidden `Agents` workspace and print its tab ID. |
| `inertial click N [--tab ID]` | Click interactive element `N` from `see --interactive`. |
| `inertial type N "text" [--tab ID]` | Type text into interactive element `N`. |
| `inertial key "Enter" [--tab ID]` | Send a key press to the tab. |
| `inertial scroll dy [--tab ID]` | Scroll vertically by `dy`. |
| `inertial goto URL [--tab ID]` | Navigate the tab to `URL`. |
| `inertial eval JS [--tab ID]` | Evaluate JavaScript in the tab. |
| `inertial wait-for SELECTOR [--tab ID] [--timeout-ms N]` | Wait until `SELECTOR` matches in the tab (default timeout `10000` ms). |
| `inertial shot [--tab] [-o file.png]` | Capture a screenshot on demand only. |
| `inertial cdp METHOD JSON [--tab ID]` | Raw Chrome DevTools Protocol passthrough (`CefBrowserHost::SendDevToolsMessage`). |
| `inertial close [--tab ID \| --all-agent]` | Close the given tab or all agent-owned tabs. |
