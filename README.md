# Inertial

A fast, battery-friendly browser for Windows 11. Rust shell on Chromium (CEF 158, Chrome-style runtime), Zen-style workspaces, smart tab sleeping, a real task manager, and built-in token-free control for coding agents.

Status: early development. [SPEC.md](SPEC.md) is the contract; [docs/](docs) has the details.

## Features

- **Sidebar layout**: workspaces with their own theme (accent, gradient, grain, light/dark), Essentials grid, pinned tabs, nestable folders, compact mode (6 px left-edge hover), split view (2–4 tabs, row/column/grid, draggable dividers), Glance (Alt+click a link for a floating preview).
- **Lazy restore**: only the active tab of the active workspace gets a live browser at startup; everything else is a placeholder until you open it.
- **Smart tab sleeping** (`crates/inertial-sleep`): a policy runs every 15 s and on power or low-memory events. It weighs how likely you are to come back to a tab (learned per-site return gaps, stored in `sleep-history.json`) against what it costs (CPU, private bytes, GPU memory, network). Tabs go Live → Throttled → Frozen → Discarded. The policy never sleeps active tabs, tabs visible in a split, tabs playing `<audio>`/`<video>`, tabs using the camera or mic, tabs with typed form input, tabs with devtools open, or agent tabs. The *Sleep aggressiveness* setting scales the thresholds or turns the policy off.
- **Task manager** (Shift+Esc, `inertial://taskmanager`): one row per process (browser, GPU, network, utilities, UI, extensions, and tab renderers mapped back to their tabs), with CPU, working set, private bytes, GPU memory and engine use, disk I/O, per-tab network rate and uptime. You can end, sleep or wake processes from it.
- **Extensions**: unpacked MV3 extensions load from the `unpackedExtensions` list in `settings.json`.
- **Mods**: every `.css` file in `%APPDATA%\Inertial\mods\` is injected into the UI and hot-reloads.
- **Power**: registers the Windows *Power saving* GPU preference (integrated GPU), follows battery saver (animations off, sleep tightens).
- **Agent control**: a per-user named pipe with a token, plus the `inertial` CLI. No TCP port, off by default.

## Build

Requirements: Windows 11 x64, Rust stable (MSVC toolchain), Visual Studio Build Tools with the C++ workload, and CMake + Ninja on `PATH`. The CEF runtime downloads automatically on the first build.

```powershell
cargo build --release          # target\release\inertial-browser.exe (browser) + inertial.exe (agent CLI)
cargo test --workspace
target\release\inertial-browser.exe
```

`scripts\package.ps1` assembles `dist\Inertial\` and `installer\inertial.iss` builds the installer.

The browser exe embeds an application manifest (`crates/inertial/app.manifest`, which declares Windows 10/11 support). Without it, Chromium's GPU process crashes at startup and compositing falls back to software.

## Agent CLI

Turn on *Agent control* in the sidebar menu or settings. The browser then serves `\\.\pipe\inertial-agent-<your SID>` and writes a fresh token to `%LOCALAPPDATA%\Inertial\agent.token`.

```powershell
inertial tabs                                  # id  workspace  sleep  title  url
inertial open https://example.com              # new agent tab in the hidden Agents workspace, prints its id
inertial see --tab ID                          # url, title, readable text (--max-chars, --interactive)
inertial click 3 --tab ID                      # also: type N "text" | key Enter | scroll 600 | goto URL | eval JS | wait-for SELECTOR
inertial shot --tab ID -o page.png
inertial cdp Page.reload "{}" --tab ID         # raw DevTools Protocol passthrough
inertial close --tab ID                        # or --all-agent
```

Add `--json` to any command for JSON output. Agent tabs never take focus and are never slept.

The pipe also accepts these raw JSON requests, used by the smoke test: `state`, `bridge {command}`, `taskmgr` and `quit`.

## Measured boot time

Measured on this dev machine (Windows 11, warm disk, release build). The browser writes `ready <ms since process creation>` to `inertial.log` once the sidebar has rendered the real session state and painted it:

| Launch | In-process | Wall clock |
|---|---|---|
| Restore of an existing session (median of 5) | **330 ms** | 343 ms |
| First launch on a fresh profile (2 runs) | 564–603 ms | 621–641 ms |

The SPEC target is under 400 ms to the first painted sidebar on a warm disk.

## Testing

`scripts\smoke.ps1` runs an end-to-end check against a throwaway profile; see [tests/README.md](tests/README.md).
