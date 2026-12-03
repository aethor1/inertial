# Smart Tab Sleeping

Inertial manages background tabs with a scoring policy (`crates/inertial-sleep`) instead of a fixed idle timeout. It balances the likelihood that you will return to a tab soon against the CPU, RAM, GPU, and background network resources that the tab is currently consuming.

## Evaluation Cadence

The core evaluates sleeping every **15 seconds**, and immediately on **memory-pressure** or **power** events (such as switching to battery or enabling battery saver). On each tick, the core sends a `Snapshot` (system power/memory state plus per-tab signals) to `Policy::decide`, receives a list of `Action` items (`Throttle`, `Freeze`, `Discard`, or `Wake`), and updates per-host return-gap `History` stored in `%LOCALAPPDATA%\Inertial\sleep-history.json`.

## Sleep Tiers

| Tier | What happens | Resources freed |
|---|---|---|
| `Live` | Normal execution | None |
| `Throttled` | Background timers are throttled; cheap and immediately reversible | Background CPU spikes |
| `Frozen` | Page lifecycle freeze stops script execution while keeping DOM and memory intact | CPU drops to 0; RAM kept |
| `Discarded` | CEF browser instance is destroyed while keeping a placeholder snapshot (URL, title, favicon, scroll position, last-active timestamp) | CPU, RAM, and GPU memory |

## How Scoring Works

Each eligible tab is scored by trading two factors against each other:

- **Predicted revisit probability**: estimated from the host's learned return-gap distribution (`History`) and per-tab frecency (recent visits over 7 days and average return gap).
- **Resource cost**: combined footprint across CPU (`cpu_pct`), private RAM (`private_bytes`), GPU memory (`gpu_bytes`), and background network activity (`net_bytes_per_sec`).

Tabs with **low revisit probability and high resource cost** are moved down tiers first. Tabs you frequently return to on a short cycle—or lightweight tabs costing very little—stay alive longer.

## Hard Exemptions

Tabs matching any of the following conditions never leave `Live`:

- Currently active tab
- Visible in split view
- Playing audio (`audible`)
- Capturing media (camera, microphone, or screen)
- Contains an unsaved form
- Actively downloading
- Has DevTools open
- Agent-owned (created via the agent pipe)

## Pressure Scaling, Workspaces & Pinned Tabs

- **Memory and power pressure**: thresholds tighten as `mem_load_pct` climbs (becoming aggressive above **80%**), tighten when running **on battery**, and tighten much further in **Windows battery saver**.
- **Inactive workspaces**: tabs in workspaces other than the active workspace sleep sooner than tabs in the active workspace.
- **Pinned and essential tabs**: receive a strong score bonus (8x keep value) so they resist sleeping longer, but they are **not** exempt from discard: one you have not used for many hours (for example overnight) is discarded like any other tab, and under heavy memory pressure sooner.

## Hysteresis, Prewarming & Discard Budget

- **No flapping**: a tab will not change sleep state back and forth within **60 seconds**.
- **User wake protection**: when you manually wake a tab, it is protected from being re-slept for at least its learned return gap.
- **Predictive prewarm**: if a host is usually revisited at the current time of day or immediately after the host you are viewing, the policy can emit a `Wake` action for a discarded tab—only when running on **AC power** and when **`mem_load_pct < 60%`**.
- **Discard budget**: at most **1/3 of tabs** can be discarded in a single tick, unless memory load reaches **`mem_load_pct >= 92%`**.

## Why This Beats a Fixed Timer

A fixed timer treats a heavy WebGL dashboard in an unused workspace the same as a lightweight reference doc you flip back to every 10 minutes. Fixed timers either fire too late—letting background tabs burn battery and saturate RAM/GPU—or fire too early, constantly discarding tabs you are actively cycling between. By combining learned per-host revisit habits with live CPU, RAM, GPU, and network cost, Inertial reclaims expensive tabs first while keeping tabs you are likely to need next warm.
