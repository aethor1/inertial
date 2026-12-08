# Inertial — build spec (source of truth for every contributor)

Windows 11 x64 browser. Rust shell around CEF (Chromium Embedded Framework, Chrome-style runtime). UI chrome is HTML/CSS/JS rendered in its own CEF browser view so mods are plain CSS. Inspired by Zen Browser's layout; no Zen code, assets or branding copied. License MIT.

## Hard requirements
- Fast cold boot: target < 400 ms to first painted sidebar on a warm disk. Only the active tab of the active workspace gets a live browser at startup; every other tab is a placeholder (url, title, favicon, scroll position, last-active timestamp).
- Smart tab sleeping across CPU, RAM and GPU (see Sleep).
- Chrome extensions load (unpacked MV3/MV2 from a folder and installed from the Chrome Web Store when CEF allows). Must work: Claude, ChatGPT, Duolingo Lazy, Search by Image, Duey. School-managed extensions are out of scope.
- GPU compositing on, but the exe registers itself for the Windows "Power saving" GPU preference (HKCU\Software\Microsoft\DirectX\UserGpuPreferences, value `GpuPreference=1;`) so the integrated GPU is used. Hardware video decode stays on.
- Animations: only `transform` and `opacity`, 120–160 ms, `cubic-bezier(.2,.8,.2,1)`. All disabled under `prefers-reduced-motion` and when the core reports battery saver (`body.battery-saver`).
- No code comments anywhere (owner's rule). Exception: `shortcut: <limit>, <when to upgrade>` lines.
- Commits: no Co-Authored-By or AI attribution lines.

## Layout (Zen-inspired)
- Vertical sidebar on the left: workspace header (name, icon, theme), Essentials grid (favicon tiles, persist across all workspaces), pinned tabs of this workspace, folders (collapsible, nestable one level), regular tabs, new-tab button, workspace switcher dots at the bottom.
- Content area to the right with rounded inner corners and a thin margin, workspace theme gradient behind it.
- Compact mode: sidebar and toolbar hide; hovering the left edge (6 px hot zone) slides the sidebar in as an overlay.
- Split view: 2–4 tabs side by side (horizontal, vertical, grid), draggable dividers.
- Glance: modified-click (Alt+click) a link opens it in a floating, rounded preview over the current page; Esc closes, a button expands it to a full tab.
- Mods: every `.css` file in `%APPDATA%\Inertial\mods\` is injected into the UI view; a mods panel lists and toggles them; hot-reload on file change.
- Workspace themes: each workspace has `{accent, gradient: [color, color, color?], grain: 0..1, mode: light|dark|auto}`.
- Task manager page (`inertial://taskmanager`, opened by Shift+Esc): one row per tab, extension, the UI view, GPU process, network/utility processes and the browser process. Columns: name, kind, sleep state, CPU %, working set, private bytes, GPU dedicated + shared memory, GPU engine %, disk I/O rate, network rate (tabs), PID, uptime. Sortable, end-process / sleep-now / wake buttons, totals row, 1 s refresh, 60 s sparkline per row.

## Shortcuts (registered at browser level, they beat the page)
- Ctrl+] next workspace, Ctrl+[ previous workspace (wraps).
- Ctrl+T new tab, Ctrl+W close, Ctrl+D bookmark or unbookmark the page, Ctrl+H history (Cmd+Y on macOS), Ctrl+J downloads (Option+Cmd+L on macOS), Ctrl+Tab / Ctrl+Shift+Tab next/prev tab in workspace, Ctrl+L focus url, Ctrl+Shift+T reopen closed, Ctrl+Alt+C toggle compact mode, Ctrl+Alt+S split with next tab, Shift+Esc task manager, Ctrl+1..9 workspace N. Clicking a tab's speaker icon mutes or unmutes it.
- macOS only (Alloy-style tabs have no Chrome accelerators; Windows tabs keep Chrome's own): Cmd+P print, Cmd+= / Cmd+- / Cmd+0 zoom in, out, reset (Chromium remembers zoom per host), Option+Cmd+I developer tools, Cmd+F find in page (a bar under the address bar; in compact mode the sidebar peeks while it has focus), Cmd+G / Shift+Cmd+G next / previous match. The find bar closes when the active tab changes.

## Crates / ownership
| Path | Owner | What |
|---|---|---|
| `crates/inertial` | Codex | the exe: CEF init/switches, windows, browser views, tab/workspace model, session store, lazy restore, shortcuts, UI bridge, extensions, glance/split/compact plumbing, agent pipe server, Windows integration (GPU pref, battery saver, power events) |
| `crates/inertial-sleep` | Opus | pure-logic sleep policy, no CEF dependency, fully unit-tested |
| `crates/inertial-taskmgr` | Opus | Windows process/GPU/IO/network metrics sampler, no CEF dependency |
| `crates/inertial-cli` | Codex | `inertial` agent CLI talking to the agent pipe |
| `ui/` | agy | sidebar, toolbar, overlays, task manager page, settings, mods panel; plain HTML/CSS/ES modules, no framework, no build step |

## UI bridge protocol (JSON)
UI → core: `window.inertial.send({cmd, ...args})` (implemented via CEF message router / `cefQuery`).
Core → UI: `window.inertial.on(event, handler)`; core calls `window.__inertialEmit(event, data)`.

Commands: `tab.new {url?, workspace?}`, `tab.activate {id}`, `tab.close {id}`, `tab.move {id, index, folder?, workspace?}`, `tab.pin {id, pinned}`, `tab.sleep {id}`, `tab.wake {id}`, `tab.mute {id}` (toggles), `tab.zoom {id, dir: "in"|"out"|"reset"}`, `tab.print {id}`, `tab.devtools {id}` (toggles), `tab.find {id, text, forward?, next?}` (empty text stops and clears), `nav.go {id, url}`, `nav.back {id}`, `nav.forward {id}`, `nav.reload {id}`, `workspace.switch {id}`, `workspace.next`, `workspace.prev`, `workspace.create {name, icon, theme}`, `workspace.update {id, ...}`, `workspace.delete {id}`, `essential.add {tabId}`, `essential.open {id}`, `essential.remove {id}`, `bookmark.toggle {tabId}`, `bookmark.open {id}`, `bookmark.remove {id}`, `history.query {text?, limit?}` (returns visits, newest first), `history.remove {url}`, `history.clear`, `downloads.list`, `downloads.cancel {id}`, `downloads.open {id}`, `downloads.show {id}`, `downloads.clear`, `folder.create {name, workspace}`, `folder.update {id, name?, collapsed?}`, `folder.delete {id}`, `split.open {tabIds, layout}`, `split.close`, `split.resize {ratios}`, `glance.open {url}`, `glance.close`, `glance.expand`, `compact.toggle`, `mods.list`, `mods.toggle {file, enabled}`, `settings.set {key, value}`, `agent.toggle {enabled}`, `taskmgr.subscribe {on}`, `taskmgr.kill {pid}`, `ui.layout {sidebarWidth, compact, contentRect}`.

Events: `state` (full State below, sent on every change, debounced 16 ms), `downloads` (list of `{id, url, path, name, received, total, state: "progress"|"complete"|"canceled"|"interrupted", time}`, on state changes and at most every 250 ms during progress), `openPanel` (`{panel: "history"|"downloads"|"settings"}` from the shortcuts and, on macOS, the app menu's Settings… item, Cmd+,), `taskmgr` (TaskSnapshot every 1 s while subscribed), `mods` (list of `{file, enabled, css}`), `power` (`{onBattery, batterySaver, percent}`), `find` (`{next?, forward?}`, opens the find bar or moves to the next match), `findResult` (`{id, count, active}`).

```ts
State = {
  activeWorkspace: string,
  workspaces: [{id, name, icon, theme: {accent, gradient: string[], grain, mode}}],
  essentials: [{id, url, title, favicon}],
  bookmarks: [{id, url, title, favicon}],
  folders: [{id, workspace, name, collapsed, parent?}],
  tabs: [{id, workspace, folder?, pinned, url, title, favicon, loading, audible, muted,
          sleep: "live"|"throttled"|"frozen"|"discarded", lastActive: number}],
  activeTab: string|null,
  split: {tabIds: string[], layout: "row"|"column"|"grid", ratios: number[]}|null,
  glance: {url, title}|null,
  compact: boolean,
  agentEnabled: boolean,
  settings: object
}
TaskSnapshot = { rows: [{pid, name, kind: "browser"|"gpu"|"ui"|"tab"|"extension"|"utility"|"network",
  tabId?, sleep?, cpu, workingSet, privateBytes, gpuDedicated, gpuShared, gpuEngine, ioRead, ioWrite,
  netRx?, netTx?, uptimeSec}], totals: {...same numeric fields} }
```
`ui/mock.js` provides a fake `window.inertial` so the UI runs standalone in any browser for development.

## Sleep (crate `inertial-sleep`)
Not a timer. Each tick (every 15 s, plus on memory-pressure and power events) the core passes a `Snapshot` and receives `Vec<Action>`.

```rust
pub enum SleepState { Live, Throttled, Frozen, Discarded }
pub struct TabSignals {
    pub id: String, pub state: SleepState, pub is_active: bool, pub visible_in_split: bool,
    pub pinned: bool, pub essential: bool, pub workspace_active: bool,
    pub audible: bool, pub capturing_media: bool, pub has_unsaved_form: bool, pub downloading: bool,
    pub has_devtools: bool, pub agent_owned: bool,
    pub idle_secs: u64, pub visits_7d: u32, pub avg_return_gap_secs: Option<u64>,
    pub cpu_pct: f32, pub private_bytes: u64, pub gpu_bytes: u64, pub net_bytes_per_sec: u64,
    pub host: String,
}
pub struct System { pub on_battery: bool, pub battery_saver: bool, pub battery_pct: Option<u8>,
    pub mem_load_pct: u8, pub avail_phys_bytes: u64, pub total_phys_bytes: u64 }
pub struct Snapshot { pub now_secs: u64, pub system: System, pub tabs: Vec<TabSignals> }
pub enum Action { Throttle(String), Freeze(String), Discard(String), Wake(String) }
pub struct Policy { /* tunables with sane defaults, serde */ }
impl Policy { pub fn decide(&self, snap: &Snapshot, history: &mut History) -> Vec<Action>; }
pub struct History { /* per-host return-gap learning, serde-persisted */ }
```
Rules:
- Hard exemptions (never beyond Live): active, visible in split, audible, capturing media, unsaved form, downloading, devtools open, agent-owned.
- Score = predicted probability of being revisited soon (from the host's learned return-gap distribution and per-tab frecency) traded against resource cost (cpu, private bytes, gpu bytes, background network). Low-probability, high-cost tabs go first.
- Tiers: Throttled (background timer throttle, cheap, reversible) → Frozen (page lifecycle freeze, CPU to 0, RAM kept) → Discarded (browser destroyed, snapshot kept, frees RAM+GPU).
- Pressure scaling: thresholds tighten with `mem_load_pct` (aggressive above 80 %), on battery, and much more in battery saver. Inactive workspaces sleep sooner than the active one. Pinned/essential tabs get a strong bonus but are not exempt from discard under heavy pressure.
- Hysteresis: a tab woken by the user is not re-slept for at least its learned return gap; no state flaps within 60 s.
- Predictive prewarm: if a host is usually revisited at this time-of-day/after this host, `Wake` a discarded tab only when on AC and memory load < 60 %.
- Budget: never discard more than 1/3 of tabs per tick except at mem_load ≥ 92 %.

## Task manager metrics (crate `inertial-taskmgr`)
```rust
pub struct ProcSample { pub pid: u32, pub cpu_pct: f32, pub working_set: u64, pub private_bytes: u64,
    pub gpu_dedicated: u64, pub gpu_shared: u64, pub gpu_engine_pct: f32,
    pub io_read_bps: u64, pub io_write_bps: u64, pub uptime_secs: u64 }
pub struct Sampler { /* holds previous counters */ }
impl Sampler { pub fn new() -> Self; pub fn sample(&mut self, pids: &[u32]) -> Vec<ProcSample>;
    pub fn children_of(root: u32) -> Vec<(u32, String /*cmdline*/)>; pub fn system() -> SystemSample; }
```
CPU/IO/memory from Win32 (`GetProcessTimes`, `GetProcessMemoryInfo`/`PROCESS_MEMORY_COUNTERS_EX2`, `GetProcessIoCounters`), GPU from PDH counters `\GPU Engine(pid_*)\Utilization Percentage` and `\GPU Process Memory(pid_*)\{Dedicated,Shared} Usage`. Process kind from the child cmdline `--type=` flag. Tab ↔ renderer PID mapping and per-tab network bytes are the core's job (CEF `CefFrame`/DevTools `Network` events).

## Agent control (for Claude Code / Codex, zero LLM tokens spent on transport)
- No TCP port. The core serves a Windows named pipe `\\.\pipe\inertial-agent-<user SID>-<profile key>` with a DACL that only allows the current user, and also requires the token in `<data directory>\agent.token` (32 random bytes hex, regenerated each launch); `INERTIAL_AGENT_PIPE` and `INERTIAL_AGENT_TOKEN_FILE` override these defaults. Toggle in the sidebar menu and settings; off = pipe closed.
- Protocol: one JSON request per line, one JSON response per line.
- `inertial` CLI (crate `inertial-cli`), output is compact text by default, `--json` for JSON:
  - `inertial see [--tab ID]` → url, title, then readable text of the active (or given) tab, trimmed to `--max-chars` (default 6000); `--interactive` lists clickable/editable elements as `[n] role "label"`.
  - `inertial tabs` → one line per tab `id  workspace  sleep  title  url`.
  - `inertial bookmarks` → `title  url` per bookmark; `inertial history [QUERY] [--limit 50]` → `title  url` per visit, newest first; `inertial downloads` → `state  name  path` per download. Read-only.
  - `inertial open URL [--new-window]` → creates an agent-owned window in the hidden `Agents` workspace, prints its tab id.
  - `inertial click N | type N "text" | key "Enter" | scroll dy | goto URL | eval JS | wait-for SELECTOR` against a tab (`--tab`).
  - `inertial shot [--tab] [-o file.png]` screenshot on demand only.
  - `inertial cdp METHOD JSON` raw Chrome DevTools Protocol passthrough (`CefBrowserHost::SendDevToolsMessage`).
  - `inertial close [--tab ID | --all-agent]`.
- Agent windows never steal focus and are exempt from sleeping while agent-owned.

## Storage
`%LOCALAPPDATA%\Inertial\` → `profile\` (CEF cache/cookies/extensions), `history.json` (one entry per URL `{url, title, time}`, newest first, at most 5000; http, https and file URLs of non-agent tabs), `downloads.json` (last 200 downloads; files are saved to the user's Downloads folder with ` (n)` suffixes on name clashes), `session.json` (State minus live fields, written atomically on change, debounced 1 s), `sleep-history.json`, `settings.json`, `agent.token`. `%APPDATA%\Inertial\mods\` for user CSS.

## Startup path (boot speed)
The mutex and URL-forwarding launch pipe are scoped to the user SID plus a stable FNV-1a 64-bit hash of the canonical, lowercased data directory (`INERTIAL_DATA_DIR`, then `INERTIAL_HOME`, then the default); launches for the same profile forward to its existing window, while different profiles run independently.
Single-instance check via named mutex → read session.json → create the window and UI view immediately with a cached first-paint HTML → create only the active tab's browser → everything else (extensions warm-up, sleep engine, taskmgr) after first paint. CEF switches: `--disable-features=Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions,CalculateNativeWinOcclusion,Prerender2,NoStatePrefetch` (occlusion is handled by us; no background prerendering), `--disable-background-networking`, `--enable-features=IntensiveWakeUpThrottling,BackForwardCache`, `--renderer-process-limit` unset, `--process-per-site`.

## Release
`cargo build --release`, `scripts/package.ps1` assembles `dist/Inertial/` (exe + CEF runtime + ui/), and an Inno Setup script `installer/inertial.iss` builds `Inertial-Setup-x64.exe`. GitHub Actions `windows-latest` workflow builds on tag `v*` and attaches the installer to the release.
