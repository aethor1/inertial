# Roadmap: lean, agent-friendly, minimal, sound

Inertial's goal is a browser that coding agents can drive cheaply and safely, that stays out of the user's way, and that costs close to nothing when idle. This plan turns that into four tracks with measurable exit criteria. It builds on [resource-plan.md](resource-plan.md) (ranked resource work, mostly Windows) and [macos-port.md](macos-port.md) (the macOS port); it does not repeat them.

Status on 2026-12-07: Windows is feature-complete for the original spec. macOS boots and browses (Alloy tabs, bookmarks, history, downloads), has agent control (2a) and real resource inputs for the sleep policy (1a).

Progress:
- Phase 0: `bench/bench.sh`, `scripts/smoke-mac.sh` and the `macos` CI job are written; the smoke test passes locally (11 checks). First macOS baseline (10 tabs, M1, busy machine) is in `bench/results/2026-12-07-macos.md`; 50-tab and real-load runs are still to do, and the CI job has not run on GitHub.
- 1a: done. Per-process CPU, footprint, resident size, disk I/O, uptime and `--type=` kinds from `proc_pid_rusage` v4, `proc_listchildpids` and `KERN_PROCARGS2`; system memory from `hw.memsize` and `kern.memorystatus_level` (the kernel's own pressure figure, simpler than `host_statistics64`); battery, AC and Low Power Mode from IOKit and `NSProcessInfo` with run-loop and notification callbacks (no more 30 s polling); memory-pressure dispatch source; occlusion notification for covered or minimized windows; idle system from `HOST_CPU_LOAD_INFO` and HID idle time. `PRIO_DARWIN_BG` lowers a same-user child from PRI 31 to 4; hidden CEF renderers were already at PRI 4 from Chromium's own backgrounding, which uses a separate knob (clearing ours leaves it in place), so ours mainly adds I/O throttling. Covered-window check (display asleep, which is how occlusion reports it; minimizing was not exercised): 10 tabs, active one live, the rest throttled after 3 minutes and frozen after 5; over a 30 s window the browser process used 0.1 % CPU and 0.23 idle wakeups/s (budget met), the whole tree about 0.9 % CPU and 1.4 wakeups/s, mostly one renderer. Machine busy with other apps; not comparable to the 12-07 baseline, which ran with the window visible. Memory load reads 52-69 % on this Mac in normal use, inside the policy's gentle band (pressure starts at 60, heavy at 90). GPU columns stay 0 (no public per-process GPU counters).
- Track 3, first part: mute (click the speaker icon), zoom, print and developer tools are commands on both platforms; their keyboard shortcuts are ours on macOS only, because Windows' Chrome-style tabs keep Chrome's own accelerators (not checked on a Windows machine, type-checked only). Verified on macOS: zoom is per host and survives a restart (Chromium's host zoom map, no store of our own), devtools opens and toggles closed, print opens its dialog. Find in page: `tab.find` plus a find bar under the address bar (Cmd+F, Cmd+G, Shift+Cmd+G, Enter, Shift+Enter, Esc), match counts from CEF's find handler; checked in the real app (no errors) and in the UI mock (bar, focus, counts, close). History in the command palette: up to 8 matching visits after tabs and bookmarks, one `history.query` per pause in typing (120 ms), filtered locally while the next answer is pending. Track 3 basics are complete. macOS polish: Settings… (Cmd+,) in the app menu opens the settings panel; an app icon (`assets/icon.svg`, rendered once into `assets/Inertial.icns` and bundled by `package-mac.sh`; Windows still has none, it needs a resource compiler step). Left: title bar following the workspace theme, and the Cmd+[ / Cmd+] owner decision.
- Services no longer wait for the first animation frame: with the screen asleep it took 60 s before the agent socket came up; a 1 s timer now covers that case.
- macOS popups: `window.open` now creates the popup as an Alloy BrowserView hosted as a tab (`on_popup_browser_view_created`), so `window.opener` and `postMessage` work (checked: opener host and a message round trip), which opener-based sign-in flows need. DevTools still get their own window. Mods hot-reload on macOS through an FSEvents stream on the mods folder (150 ms coalescing, like the Windows watcher), with the Windows watcher's test ported. Open question for both platforms: a page that calls `window.close()` leaves its tab behind as discarded instead of closing it.
- 2b, first item: `inertial bookmarks`, `inertial history [QUERY] [--limit N]` and `inertial downloads` (read-only), checked live. The CLI's pipe tests now also run on macOS against a Unix socket (11 tests), which closes the last open item of 2a.
- Bench re-run (10 tabs, display awake): Inertial 937 MB / 4.1 % CPU vs Chrome 584 MB / 0.4 %; Chrome itself moved from 878 MB at the first baseline, so not like-for-like. Inertial renderers average about 60 MB against Chrome's 33 MB: next memory target.
- 2a: done locally. Agent socket server and CLI client, launch forwarding, `application:openURLs:` and the http/https/html declarations in Info.plist, with 6 new tests and smoke coverage.

## Budgets (the definition of "lean")

Chromium sets the floor: roughly 150-300 MB across processes for one tab. Inertial's job is to add almost nothing on top of that and to make tabs the user is not looking at cost close to zero. Phase 0 measures where Inertial stands today; the targets below become pass/fail checks in `bench/` once the baseline exists.

| Budget | Target | How it is measured |
|---|---|---|
| Boot to first painted sidebar, warm disk | < 400 ms | `ready` line in `inertial.log` (exists) |
| Browser process idle CPU, window covered, all tabs asleep | < 0.5 % and < 5 wakeups/s | `top -stats pid,cpu,idlew` (macOS), Task Manager sampler (Windows) |
| UI view (sidebar renderer) memory | < 60 MB | per-process footprint |
| Overhead vs Chrome, same 10 live tabs | no more memory, no more CPU | `bench/` comparison run |
| Frozen tab | 0 % CPU | sleep tier + process sampler |
| Discarded tab | no renderer process | process list vs tab list |
| 260-tab session (owner's real load), steady state | within resource-plan.md targets | `bench.ps1 -UrlFile ... -Tabs All`, macOS equivalent |

## Phase 0: measure first (1 PR)

Nothing below should ship on a guess.

- `bench/bench.sh`: the macOS counterpart of `bench.ps1`. Same URL list format, runs Inertial, Chrome and Safari at 1, 10 and 50 tabs, records footprint (`footprint`/`ps`), CPU and idle wakeups (`top`), writes `bench/results/<date>-macos.md`. No root needed; `powermetrics` energy numbers are an optional manual step.
- A macOS CI job: fmt, clippy `-D warnings`, `cargo test`, `scripts/package-mac.sh`, and a smoke run that boots the app with a temp profile, waits for `ready`, opens one URL and quits. Today only Windows CI exists.

Done when: a committed baseline for both platforms and a green macOS CI job.

## Track 1: lean

### 1a. macOS parity (the policy is blind there today)
The sleep policy weighs each tab's cost against its chance of being revisited. On macOS every cost input is zero and no system events arrive, so it degrades to idle time only.

| Item | Where | Replace stub with |
|---|---|---|
| Per-process CPU, memory, disk I/O, children and their `--type=` | `crates/inertial-taskmgr/src/macos.rs`, `resources/macos.rs` | `proc_pid_rusage`, `proc_listchildpids`, `KERN_PROCARGS2` (no new crates) |
| System memory load | `inertial-taskmgr` `Sampler::system()` | `host_statistics64` |
| Memory-pressure events | `platform/macos.rs` `watch_low_memory` | `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE` |
| Battery, AC, Low Power Mode | `platform/macos.rs` `power`, `PowerNotifications` | `IOPSCopyPowerSourcesInfo`, `NSProcessInfo.lowPowerModeEnabled` and its notification |
| Window covered or minimized | `runtime/macos.rs`, `resources/macos.rs` `window_covered` | `NSWindow.occlusionState` and its notification |
| Lower priority for sleeping renderers | `resources/macos.rs` `set_process_sleeping` | `setpriority(PRIO_DARWIN_PROCESS, pid, PRIO_DARWIN_BG)`; verify it sticks on a CEF renderer, drop it if not |

Done when: the task manager shows real numbers on macOS, and a covered window with sleeping tabs meets the idle budget.

### 1b. Built-in content blocker (largest single win, both platforms)
Item 1 of resource-plan.md. Ads and trackers are most of the background CPU and network of real pages.

- Ship an MV3 extension with `declarativeNetRequest` rule lists (EasyList + EasyPrivacy subset) loaded through the existing `--load-extension` path; no background page, rules run in the browser process.
- Lists update with each Inertial release, not in the background (no extra network or process).
- Per-site off switch in the sidebar (one click), stored in settings.
- First a spike: confirm DNR rules apply to Alloy-style tabs on macOS (content scripts do; DNR is unverified).

Done when: bench shows the expected drop on ad-heavy pages (resource-plan.md estimates 20-40 % CPU, 10-25 % renderer RAM) and the breakage switch works.

### 1c. Remaining resource-plan items
- Item 3, host-aware discard: wire `TabSignals.renderer` from `self.pids` in `run_policy` (policy side already done).
- Item 6, hide everything when minimized or covered: Windows has the hooks; macOS comes with 1a.
- Item 8 (trim frozen working sets) and item 9 (low-end mode on battery, opt-in): Windows first, macOS equivalents only if the bench says they matter.
- UI view: stop timers and CSS animations while the window is hidden; check against the UI budget.

## Track 2: agent-friendly

### 2a. Agent control on macOS (top priority overall)
The feature that defines Inertial does not exist on macOS yet.

- Unix-socket server in `agent/macos.rs` and client in `inertial-cli`: socket in the data directory, directory `0700`, socket `0600`, `getpeereid` must match our uid, same per-launch token and protocol as the Windows pipe. Share the line-protocol loop (`serve`) between the two transports now that there are two.
- Same socket transport for `launch/macos.rs` (second launch forwards URLs), plus `application:openURLs:` so Inertial can be the default browser.
- Port the pipe tests in `agent/windows.rs` and `inertial-cli/tests/pipe.rs` to the socket; re-enable the Agent Control switch in Settings on macOS.

Done when: `inertial open/see/click/close` work on macOS against the packaged app and the ported tests pass in macOS CI.

### 2b. Cheaper, more deterministic driving (both platforms)
Each item keeps output compact and removes a reason for agents to poll or retry.

- Stable element references: `see --interactive` refs survive re-renders that don't remove the element, so an agent can `see` once and act several times.
- Built-in waits: `goto`, `click` and `type` wait for the resulting navigation or network idle (bounded by `--timeout-ms`) and return the new URL and title, so a follow-up `see` is often unnecessary.
- `fill N "text" M "text" ...` and `select N option` in one request.
- Read-only library access: `inertial bookmarks`, `inertial history --query`, `inertial downloads` (the core already has the data and commands).
- `inertial mcp`: the same commands exposed as an MCP server over stdio, so Claude Code and Codex can use Inertial as native tools with no network port and no extra process beyond the CLI.

### 2c. Safety for an agent driving a real profile
- Visible state: the sidebar shows when an agent is connected and what it last did (the agent status log already exists in the core).
- One-key stop: a shortcut and button that closes all agent tabs and turns agent control off.
- Separate cookies for agent tabs as an option (own CEF request context with its own cache path), so agents act signed-out unless the user allows otherwise. Owner decision: default on or off.
- Persisted audit log of agent commands (local file, rotated).
- Out of scope for now: per-action human confirmation. Revisit once real agent use shows which actions need it.

## Track 3: minimal

The rule: a feature ships only if a large share of users need it weekly, and it must not cost anything while unused (no background work, no extra process).

Complete the basics, then stop:

| Missing today | Shortcut (Windows / macOS) | Note |
|---|---|---|
| Find in page | Ctrl+F / Cmd+F | CEF `BrowserHost::find`; small bar in the UI |
| Zoom per site | Ctrl+= - 0 / Cmd+= - 0 | CEF zoom level; remembered per host |
| Print | Ctrl+P / Cmd+P | CEF `print` |
| Developer tools | F12 / Option+Cmd+I | CEF `show_dev_tools`; already counted by the sleep policy |
| Mute tab | click the speaker icon | the UI already shows audible state |
| History in the command palette | | reuse `history.query` |

Keep the shell quiet:
- Keyboard first: everything reachable from the command palette.
- No accounts, sync, telemetry, news feeds or built-in AI panels.
- Settings fit on one screen; prefer good defaults over options.
- macOS polish left from the port: Settings (Cmd+,) in the app menu, an app icon (both platforms lack one), title bar following the workspace theme, and the Cmd+[ / Cmd+] decision (workspaces vs back/forward).

## Track 4: sound foundations

| Item | Why | Done when |
|---|---|---|
| CEF update cadence | Security fixes land in Chromium every few weeks; Inertial is pinned to CEF 158 | A script bumps the `cef` crate and CI runs both platforms; target no more than two weeks behind Chrome stable |
| Developer ID signing and notarization (macOS), Authenticode (Windows) | Gatekeeper and SmartScreen, and stable Keychain access | Signed releases; remove `--use-mock-keychain` so cookies are encrypted with a real Keychain key again |
| CEF sandbox on | Renderer compromise must not reach the user's files | macOS helpers use `cef::sandbox`, Windows uses the bootstrap executable; smoke tests pass with the sandbox on |
| Updates | Users must get security fixes | Check GitHub releases at startup at most daily, prompt, download and swap; no background service |
| Real extensions | SPEC promises Claude, ChatGPT, Duolingo Lazy, Search by Image, Duey | Each verified on Windows (Chrome style) and macOS (Alloy style); side panels and popups are the known risk on macOS |
| Crash recovery | Already have session restore | Keep; add a local crash log only, no upload |

## Order

1. Phase 0: macOS bench and CI.
2. Agent control on macOS (2a) and macOS parity (1a), in parallel; they touch different files.
3. Content blocker (1b) and the browser basics (Track 3), in parallel.
4. Agent surface (2b) and agent safety (2c).
5. Foundations (Track 4): signing and the CEF update script first, sandbox and updates next. Signing can start any time once a Developer ID exists.

## Owner decisions

1. Apple Developer ID and a Windows code-signing certificate (needed for Track 4 and to drop the mock keychain).
2. Agent tabs: separate cookies by default or shared with the user's profile.
3. Content blocker on by default, and which lists.
4. Cmd+[ / Cmd+] on macOS: workspaces (as on Windows) or back/forward (macOS convention).
5. Update mechanism: in-app swap or "new version available" link only.
