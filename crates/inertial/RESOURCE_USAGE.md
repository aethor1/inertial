# Resource controls

The bundled `cef_version.h` identifies CEF 158.0.6, commit
`23f1736e2d5e65155607a588e09ab3efd254dd38`, and Chromium 158.0.8127.89.

## Renderer priorities

Chromium already enables EcoQoS for background processes through
[`UseEcoQoSForBackgroundProcess`](https://github.com/chromium/chromium/blob/158.0.8127.89/base/process/process_win.cc).
Its [`renderer priority aggregation`](https://github.com/chromium/chromium/blob/158.0.8127.89/content/browser/renderer_host/render_process_host_impl.cc)
uses visible widgets and media streams, rather than Inertial's sleep states.
The Windows implementation does not also set `ProcessMemoryPriority`.
Consequently it does not implement the requested pair of controls or clear them
when a hidden tab becomes Live. The overlapping native EcoQoS feature is disabled
so it cannot race the shell's explicit sleep and wake decisions.

The shell enables `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` and
`MEMORY_PRIORITY_LOW` only when every mapped owner of a renderer is asleep.
Live, active, split, audible, capturing and agent-owned tabs prevent this, as do
UI and glance owners sharing the PID. Wake restores execution speed and normal
memory priority. Changes are applied on state and PID updates, without polling.

## Cached pages and spare renderers

[`SpareRendererForSitePerProcess` and `BackForwardCache`](https://github.com/chromium/chromium/blob/158.0.8127.89/content/public/common/content_features.cc)
are the exact feature names in the pinned Chromium version. Both are disabled.
Disabling BFCache globally is the smallest reliable way to avoid retaining
background history documents; foreground back/forward navigation also reloads
instead of restoring a cached live page.

## Idle work and visibility

Sleep sampling refreshes CPU and RAM each tick and GPU counters every fourth
tick, retaining the last GPU readings between refreshes. The task manager keeps
its full sampling cadence while visible. After a minute without state changes,
sleep ticks move from 15 to 60 seconds only when Windows reports at least 95%
idle CPU, no input for a minute, and memory load below 80%. State changes return
the cadence to 15 seconds. Memory pressure and power notifications still invoke
the policy immediately.

Windows visibility events trigger a debounced check of the regions left visible
above the root window. Minimized, hidden and fully covered windows hide content,
splits, glance and UI. CEF's `WasHidden` only supports windowless browsers, so
native child windows and the UI BrowserView are also hidden. UI page lifecycle
freezing pauses timers and animation work until visibility returns. Audible and
capturing views stay running. Layered and transparent windows are conservatively excluded from opaque
coverage; they may leave rendering running when an overlay visually covers it.
