# Architecture

Inertial is a Windows 11 x64 browser built as a Rust shell around CEF (Chromium Embedded Framework, Chrome-style runtime). Its chrome is plain HTML, CSS, and ES modules rendered inside a dedicated CEF browser view so user mods are standard CSS files.

## Process Model

- **Browser process (`crates/inertial`)**: owns the native Win32 window, CEF lifecycle, tab/workspace state, session persistence, global shortcuts, extensions, Glance/split/compact layout plumbing, the UI bridge, Windows power/GPU integration, and the agent pipe server.
- **UI view (dedicated CEF browser)**: renders `ui/` (sidebar, toolbar, overlays, task manager page `inertial://taskmanager`, settings, mods panel). User `.css` files in `%APPDATA%\Inertial\mods\` are injected directly into this view.
- **Renderer, GPU, network, and utility processes**: standard CEF multi-process children. Process kinds (`browser`, `gpu`, `ui`, `tab`, `extension`, `utility`, `network`) are identified from child process `--type=` flags by `inertial-taskmgr`, while the core maps tabs to renderer PIDs and tracks per-tab network bytes via CEF/DevTools `Network` events.
- **GPU preference**: GPU compositing and hardware video decode stay enabled, and the executable registers itself under `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` with `GpuPreference=1;` so Windows routes it to the integrated (power-saving) GPU.
- **Agent pipe server**: hosted inside the browser process on `\\.\pipe\inertial-agent-<user SID>` (no TCP port). See [agent-control.md](agent-control.md).

```mermaid
flowchart TB
    subgraph BrowserProc["Browser Process - crates/inertial"]
        Core["CEF Shell, Tabs, Workspaces, Session, Shortcuts"]
        Sleep["crates/inertial-sleep"]
        TaskMgr["crates/inertial-taskmgr"]
        Pipe["Agent Named Pipe Server"]
        Core --> Sleep
        Core --> TaskMgr
        Core --> Pipe
    end

    subgraph ChildProcs["CEF Child Processes"]
        UI["UI View Browser - ui/"]
        Renderers["Tab and Extension Renderers"]
        GPU["GPU Process"]
        Util["Network and Utility Processes"]
    end

    CLI["inertial CLI - crates/inertial-cli"]

    Core <-->|"window.inertial bridge"| UI
    Core --> Renderers
    Core --> GPU
    Core --> Util
    CLI <-->|"Named Pipe JSON lines"| Pipe
```

## Workspace & Crates

| Path | Responsibility |
|---|---|
| `crates/inertial` | Main executable: CEF init and switches, windows, browser views, tab/workspace model, session store, lazy restore, shortcuts, UI bridge, extensions, Glance/split/compact plumbing, agent pipe server, Windows integration (GPU preference, battery saver, power events). |
| `crates/inertial-sleep` | Pure-logic tab sleeping policy with no CEF dependency, unit-tested in isolation. |
| `crates/inertial-taskmgr` | Windows process, CPU, memory, GPU (PDH), and I/O metrics sampler with no CEF dependency. |
| `crates/inertial-cli` | `inertial` CLI binary that talks to the local agent named pipe. |
| `ui/` | Sidebar, toolbar, overlays, task manager page, settings, and mods panel; plain HTML/CSS/ES modules with no framework and no build step. |

## UI Bridge Protocol

Communication between the Rust core and the UI CEF browser view uses JSON over two primitives:

- **UI to core**: `window.inertial.send({cmd, ...args})`, backed by the CEF message router (`cefQuery`).
- **Core to UI**: `window.inertial.on(event, handler)`, dispatched when the core invokes `window.__inertialEmit(event, data)`.
- **Standalone development**: `ui/mock.js` provides a fake `window.inertial` so `ui/` can be opened and developed in any browser without CEF.

### Commands (UI to Core)

| Group | Commands |
|---|---|
| Tabs | `tab.new {url?, workspace?}`, `tab.activate {id}`, `tab.close {id}`, `tab.move {id, index, folder?, workspace?}`, `tab.pin {id, pinned}`, `tab.sleep {id}`, `tab.wake {id}` |
| Navigation | `nav.go {id, url}`, `nav.back {id}`, `nav.forward {id}`, `nav.reload {id}` |
| Workspaces | `workspace.switch {id}`, `workspace.next`, `workspace.prev`, `workspace.create {name, icon, theme}`, `workspace.update {id, ...}`, `workspace.delete {id}` |
| Essentials | `essential.add {tabId}`, `essential.remove {id}` |
| Folders | `folder.create {name, workspace}`, `folder.update {id, name?, collapsed?}`, `folder.delete {id}` |
| Layout & overlays | `split.open {tabIds, layout}`, `split.close`, `split.resize {ratios}`, `glance.open {url}`, `glance.close`, `glance.expand`, `compact.toggle`, `ui.layout {sidebarWidth, compact, contentRect}` |
| Mods, settings & agent | `mods.list`, `mods.toggle {file, enabled}`, `settings.set {key, value}`, `agent.toggle {enabled}` |
| Task manager | `taskmgr.subscribe {on}`, `taskmgr.kill {pid}` |

### Events (Core to UI)

| Event | Payload | Frequency |
|---|---|---|
| `state` | Full `State` object | On every state change, debounced 16 ms |
| `taskmgr` | `TaskSnapshot` (`rows` + `totals`) | Every 1 s while subscribed |
| `mods` | List of `{file, enabled, css}` | On request and on file change |
| `power` | `{onBattery, batterySaver, percent}` | On power state changes |

### State Shape

```ts
type State = {
  activeWorkspace: string;
  workspaces: Array<{
    id: string;
    name: string;
    icon: string;
    theme: {
      accent: string;
      gradient: string[];
      grain: number;
      mode: "light" | "dark" | "auto";
    };
  }>;
  essentials: Array<{
    id: string;
    url: string;
    title: string;
    favicon: string;
  }>;
  folders: Array<{
    id: string;
    workspace: string;
    name: string;
    collapsed: boolean;
    parent?: string;
  }>;
  tabs: Array<{
    id: string;
    workspace: string;
    folder?: string;
    pinned: boolean;
    url: string;
    title: string;
    favicon: string;
    loading: boolean;
    audible: boolean;
    muted: boolean;
    sleep: "live" | "throttled" | "frozen" | "discarded";
    lastActive: number;
  }>;
  activeTab: string | null;
  split: {
    tabIds: string[];
    layout: "row" | "column" | "grid";
    ratios: number[];
  } | null;
  glance: {
    url: string;
    title: string;
  } | null;
  compact: boolean;
  agentEnabled: boolean;
  settings: object;
};
```

## Startup Path

Cold boot targets under 400 ms to first painted sidebar on a warm disk:

1. Single-instance check via a Windows named mutex.
2. Read `session.json` from `%LOCALAPPDATA%\Inertial\`.
3. Create the main window and UI view immediately using cached first-paint HTML.
4. Create a live CEF browser for only the active tab of the active workspace. All other restored tabs start as lightweight placeholders (URL, title, favicon, scroll position, last-active timestamp).
5. Defer extensions warm-up, the sleep engine, and the task manager sampler until after first paint.

### CEF Command-Line Switches

- `--disable-features=Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions,CalculateNativeWinOcclusion` (native occlusion is handled by Inertial)
- `--disable-background-networking`
- `--enable-features=IntensiveWakeUpThrottling,BackForwardCache`
- `--process-per-site`
- `--renderer-process-limit` left unset

## Sleep Tiers

Tab lifecycle is governed by `crates/inertial-sleep` across four states: `Live`, `Throttled`, `Frozen`, and `Discarded`. See [tab-sleeping.md](tab-sleeping.md) for the full scoring, pressure, and hysteresis rules.

```mermaid
stateDiagram-v2
    [*] --> Live
    Live --> Throttled : Throttle - low revisit odds vs cost
    Throttled --> Frozen : Freeze - score keeps falling or pressure rises
    Frozen --> Discarded : Discard - high cost, within per-tick budget
    Throttled --> Live : User activation or Wake action
    Frozen --> Live : User activation or Wake action
    Discarded --> Live : User activation or predictive prewarm
    note right of Live
        Hard exemptions never leave Live:
        active tab, visible in split, audible,
        capturing media, unsaved form, downloading,
        devtools open, agent-owned
    end note
```

## Storage Layout

| Location | Contents |
|---|---|
| `%LOCALAPPDATA%\Inertial\profile\` | CEF cache, cookies, and extensions |
| `%LOCALAPPDATA%\Inertial\session.json` | Persisted `State` minus live-only fields; written atomically on change, debounced 1 s |
| `%LOCALAPPDATA%\Inertial\sleep-history.json` | Per-host return-gap learning history for `inertial-sleep` |
| `%LOCALAPPDATA%\Inertial\settings.json` | Persisted browser settings |
| `%LOCALAPPDATA%\Inertial\agent.token` | 32 random bytes (hex), regenerated on each launch for agent pipe auth |
| `%APPDATA%\Inertial\mods\` | User `.css` mods injected into the UI view with hot-reload on file change |
