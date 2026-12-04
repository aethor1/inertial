# Resource plan: idle CPU, RAM, GPU and battery at ~260 tabs

Target: the owner's normal load (about 260 tabs across ~110 sites, most of them asleep). Package size may grow to 2 GB; runtime cost may not. Ranked by expected impact per unit of risk. Impact figures are estimates to be confirmed with `bench/bench.ps1 -UrlFile <private list> -Tabs All`; none are measured yet. Items marked **core** live in `crates/inertial` and are the next task for whoever owns it.

## Already in place
- `--process-per-site`, `--disable-background-networking`, `IntensiveWakeUpThrottling`, Translate / MediaRouter / OptimizationHints off.
- Lazy restore (only the active tab gets a browser at boot), `was_hidden` on background tabs, four sleep tiers driven by `crates/inertial-sleep`.
- Power-saving GPU preference, hardware video decode on.

## Ranked changes

| # | Change | Where | Expected impact | Risk |
|---|---|---|---|---|
| 1 | Ship a built-in MV3 content blocker (declarativeNetRequest rule lists, no background page). The size budget absorbs the lists. | core + package | Largest win for live tabs: ad/tracker scripts are most of the background CPU and network of news, feed and reference sites. Estimate 20-40 % less CPU and 10-25 % less renderer RAM on ad-heavy tabs. | Medium: site breakage; needs a per-site off switch. DNR runs in the browser process, so no extra renderer. |
| 2 | EcoQoS and low memory priority for Throttled/Frozen renderers: `SetProcessInformation(ProcessPowerThrottling, EXECUTION_SPEED)` and `ProcessMemoryPriority = MEMORY_PRIORITY_LOW` on the renderer PID when a tab leaves Live; clear both on wake. First check whether CEF 158 already does this for hidden renderers. | core | Battery: background renderers run on efficiency cores at lower clocks. RAM: their pages are trimmed first under pressure, before the active tab's. | Low: reversible per process. With process-per-site one renderer can host a live and a sleeping tab, so apply only when every tab on that PID is asleep. |
| 3 | Host-aware discard: with process-per-site, discarding one tab frees nothing while another tab of the same site stays alive in that renderer. Ask the policy for all tabs of a host together, or rank hosts by the RAM a discard actually frees. | core + sleep | At 110 sites and ~2.4 tabs/site, many discards today free only the tab's DOM, not the ~40-80 MB process floor. Estimate 0.5-1.5 GB at 260 tabs. | Medium: needs the tab to PID map (already there for the task manager) and a policy change. |
| 4 | Turn off the spare renderer (`--disable-features=SpareRendererForSitePerProcess`) and cap or disable BackForwardCache for background tabs. bfcache keeps the previous page of each tab alive; at 260 tabs that is memory nobody sees. | core | 30-60 MB for the spare renderer; up to one extra page per live tab for bfcache. | Low: slightly slower first navigation after a new tab and slower back/forward. Check the exact bfcache parameter name in the CEF 158 feature list before shipping. |
| 5 | Make the sleep tick cheap and adaptive. Each 15 s tick samples every process, including PDH GPU counters, which are costly to query. Sample CPU/RAM every tick, GPU every 4th tick or only when a tab is Live and GPU-heavy; stretch the tick to 60 s when nothing changed in the last minute and the system is idle; keep the low-memory event path. | core | Removes a fixed background cost of the browser process itself, which matters most when everything else is asleep. | Low. |
| 6 | Hide everything when the window is minimized or fully covered. Native occlusion is turned off (`CalculateNativeWinOcclusion`) because the core is meant to handle it: confirm that minimizing calls `was_hidden(true)` on the active tab, split tabs and the UI view, and that the UI view stops its timers and CSS animations. | core + ui | GPU and compositor work drop to near zero while the window is not visible. | Low to medium: must not stop audible or capturing tabs. |
| 7 | Sleep policy: pinned tabs are now a strong bonus instead of an absolute shield below 90 % memory (done in this PR). | sleep | Pinned tabs unused for hours (overnight) no longer hold RAM. On the simulator, 6 % fewer regret reloads at the same RAM on the 260-tab world, 3.5 % on the 150-tab world, with no extra background reloads. | Low: the first click on a pinned tab after a long break reloads it. |
| 8 | Trim the working set of frozen renderers (`EmptyWorkingSet` / `SetProcessWorkingSetSizeEx`) after a tab has been Frozen for a few minutes. Windows compresses the pages instead of dropping them. | core | Lower working set for Frozen tabs without a reload; private bytes unchanged. | Medium: first interaction after wake pages memory back in (tens to hundreds of ms). |
| 9 | Low-end device mode (`--enable-low-end-device-mode`) when battery saver is on, applied at the next restart. | core | Large renderer and GPU memory savings (smaller tile and image caches, 16-bit tiles). | Medium: visibly lower image quality; needs a restart, so offer it as a setting rather than switching silently. |
| 10 | `--renderer-process-limit` or relaxing site isolation. | core | Biggest RAM saving on paper (fewer processes). | High: weakens Spectre-class isolation between sites. Not recommended as a default; at most an opt-in. |

## Sleep policy: what the simulator says
`crates/inertial-sleep/examples/simulate.rs --heavy` models the owner's habit: 260 tabs, 110 hosts, 164 rarely revisited reference tabs open all week (all starting discarded to match lazy restore), 16 GB RAM with memory spikes. Regret reloads at the 30 min timer's average RAM, seed `0x1BE771A1`:

| | regret reloads |
|---|---:|
| 30 min timer (6.18 GB) | 3905 |
| policy before this PR | ~2590 |
| policy after this PR | ~2430 |
| perfect knowledge of the future | ~1400 |

Unseen seeds 1-5: 0.63-0.66x the timer's regrets at matched RAM (default `aggressiveness = 0.5` sits slightly above the 30 min timer's RAM on seeds 1-5: 5.94-6.07 GB vs 5.84-6.02 GB). The strict bar (0.5x at no more RAM) stays unmet. The only setting that met it reloads tabs in the background before you return to them, including on battery and under memory pressure: about 1100 extra reloads a day and twice the policy's CPU. That costs battery, so it was rejected; `policy_beats_timer` stays ignored with the reason.
