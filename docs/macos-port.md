# macOS port plan

Goal: ship Inertial on macOS from the same repo, workspace and `ui/` as the Windows build, with Windows behaviour unchanged. One codebase, `cfg`-split modules behind the APIs that already exist. No fork, no second UI.

Status: plan only. Nothing below is implemented.

## What already ports

Checked with `cargo check` on macOS (Apple silicon), CEF 158 / cef-rs `158.0.0+158.0.6`:

| Crate / path | macOS today | Work |
|---|---|---|
| `inertial-sleep` | builds | none (pure logic) |
| `inertial-import` | builds | default Chrome path only (`~/Library/Application Support/Google/Chrome`) |
| `inertial-cli` | 1 error (`pipe_options` is `cfg(windows)`) | Unix socket transport, `data_dir()` default |
| `inertial-taskmgr` | 17 errors (Win32/PDH) | new macOS sampler |
| `inertial` | not attempted (Win32 throughout) | most of the work, below |
| `ui/` | portable | Cmd labels, traffic-light inset, platform class |
| `scripts/`, `bench/`, `tests/e2e.ps1`, `installer/` | Win32 PowerShell / Inno | new shell scripts, `.app`/DMG packaging |

cef-rs already has the macOS pieces we need: `cef::library_loader::LibraryLoader` (loads `Chromium Embedded Framework.framework` before any CEF call), `cef::application_mac` (`CefAppProtocol` for the `NSApplication` subclass), Views `BrowserView`s for tabs (see M0; `set_as_child` exists but is unusable for tabs on mac), and `cef::build_util::mac::bundle` (the `bundle-cef-app` tool) which lays out the `.app` with the five helper apps (`Helper`, `Helper (GPU)`, `Helper (Renderer)`, `Helper (Plugin)`, `Helper (Alerts)`). CEF 158 also launches helpers from `Helper (Aperitif)`, `(Aperitif Alerts)`, `(Aperitif GPU)` and `(Aperitif Renderer)` variants (Chromium feature `kAperitifHelpers`) that cef-rs's bundler does not create; a missing one makes every child launch fail with error 1003. `scripts/package-mac.sh` creates all nine.

## Windows-only surface, by file

| File | Windows mechanism | macOS replacement |
|---|---|---|
| `inertial/src/main.rs` | `windows_subsystem`, single exe re-enters as CEF subprocess via `execute_process` | `LibraryLoader::new(exe, false).load()` first; separate small helper binary (`inertial-helper`) that loads with `helper = true` and calls `execute_process` |
| `runtime.rs` `run()` | `execute_process` on self, `no_sandbox: 1` | main exe skips `execute_process`; `NSApplication` subclass conforming to `CefAppProtocol` created before `initialize`; keep `no_sandbox` at first |
| `runtime.rs` `create_browser_at`, `position`, `detach_child` | tab browsers are child HWNDs: `set_as_child`, `WS_VISIBLE`/`WS_EX_NOACTIVATE`, `SetWindowPos` (scaled to physical px), `ShowWindow`, `SetParent` | per M0: Alloy-style `BrowserView` per tab, `window.add_child_view`, `View::set_bounds`/`set_visible` (DIP, top-left), rects re-applied in `on_layout_changed`, close = `do_close` 1 + `remove_child_view` + drop the reference. Not native `NSView` children (no mouse input, no Chrome style) |
| `runtime.rs` `visibility_event` | `SetWinEventHook` foreground/minimize/occlusion events | `NSWindowDidChangeOcclusionStateNotification`, `didMiniaturize`/`didDeminiaturize`, `didBecomeKey` observers calling the same `update_window_visibility` |
| `runtime.rs` `on_pre_key_event`, `shortcut()` | `os: *mut MSG`, Ctrl mask `4` | `os` is `*mut u8` on mac; primary modifier is Command (`EVENTFLAG_COMMAND_DOWN` = 128). One `primary_modifier()` helper |
| `platform.rs` | named mutex, `FindWindowW`/`SetForegroundWindow`, registry GPU pref, `GetSystemPowerStatus`, `RegisterPowerSettingNotification`, low-memory notification, `TerminateProcess`, `GetProcessTimes`, HKLM Chrome forcelist | `flock` on `<data>/instance.lock`; `NSApp activateIgnoringOtherApps`; GPU pref via `Info.plist` `NSSupportsAutomaticGraphicsSwitching = true` (no code); IOKit `IOPSCopyPowerSourcesInfo` + `IOPSNotificationCreateRunLoopSource`; `NSProcessInfo.lowPowerModeEnabled` + its change notification (battery saver); `DISPATCH_SOURCE_TYPE_MEMORYPRESSURE`; `kill(pid, SIGKILL)`; `proc_pidinfo` start time; forcelist returns empty (managed Chrome is out of scope per SPEC) |
| `resources.rs` `set_process_sleeping` | EcoQoS power throttling + low memory priority | `setpriority(PRIO_DARWIN_PROCESS, pid, PRIO_DARWIN_BG)` / `0` to restore. Must be verified on a CEF renderer we spawned; drop it on mac if it does not stick |
| `resources.rs` `window_covered` | Z-order rectangle walk | `NSWindow.occlusionState` (built in, cheaper) |
| `watchers.rs` (mods hot-reload) | `FindFirstChangeNotificationW` | `kqueue` `EVFILT_VNODE` on the mods dir (libc only, no new crate) |
| `agent.rs` | per-user named pipe, SID DACL, `CancelSynchronousIo` read guard | Unix domain socket `<data>/agent.sock`, dir `0700`, socket `0600`, `getpeereid` must equal our uid, token check unchanged; read guard becomes `set_read_timeout` |
| `launch.rs` | launch pipe `inertial-open-<SID>`, UNC / `\\?\` path handling | `<data>/open.sock` with the same rules, for terminal launches only. Default-browser opens arrive as Apple Events: implement `application:openURLs:` on the app delegate and feed `open_external_urls`. Path-to-URL: POSIX branch |
| `model.rs` atomic save | `MoveFileExW` | already falls back to `fs::rename` (atomic on APFS); add `fsync` of the dir |
| `inertial-cli` | pipe client, SID, server PID check | socket client, `data_dir()` default `~/Library/Application Support/Inertial` |
| `inertial-taskmgr` | `GetProcessTimes`, `GetProcessMemoryInfo`, `GetProcessIoCounters`, PDH GPU counters, Toolhelp, `NtQueryInformationProcess` cmdline | `proc_pid_rusage(RUSAGE_INFO_V4)` (CPU time, `ri_resident_size` = working set, `ri_phys_footprint` = private bytes, `ri_diskio_bytes*`), `proc_listchildpids`, `sysctl KERN_PROCARGS2` for the `--type=` cmdline, `host_statistics64` for system memory. **No public per-process GPU counters on macOS**: GPU columns report 0 and the sleep policy's `gpu_bytes` input is 0 |
| `build.rs`, `app.manifest` | MSVC manifest embed | no-op on mac (already gated on `msvc`) |

## Paths (SPEC amendment)

| Item | Windows | macOS |
|---|---|---|
| data dir (`profile/`, `session.json`, `settings.json`, `sleep-history.json`, `agent.token`, `inertial.log`) | `%LOCALAPPDATA%\Inertial\` | `~/Library/Application Support/Inertial/` |
| mods | `%APPDATA%\Inertial\mods\` | `~/Library/Application Support/Inertial/mods/` |
| agent transport | `\\.\pipe\inertial-agent-<SID>-<profile key>` | `<data>/agent.sock` (the profile key is implicit in the path) |
| Chrome import source | `%LOCALAPPDATA%\Google\Chrome\User Data` | `~/Library/Application Support/Google/Chrome` |

`INERTIAL_DATA_DIR`, `INERTIAL_HOME`, `INERTIAL_AGENT_PIPE`, `INERTIAL_AGENT_TOKEN_FILE` keep working. Socket paths are limited to 104 bytes; if `<data>/agent.sock` is too long, fall back to `$TMPDIR/inertial-<profile key>.sock`.

## Code layout

Keep the existing crates and public function names; split the bodies:

- Each module with OS code keeps its portable logic in `<module>.rs` and its OS code in `<module>/windows.rs` (later `<module>/macos.rs`), re-exported under the same names: `platform`, `watchers`, `agent`, `launch`, `resources`, `runtime` in `inertial`, plus `inertial-cli` and `inertial-taskmgr` (done in M1).
- A tab host seam inside `runtime.rs` (create, set bounds, show/hide, close, focus): HWND children on Windows, Views child `BrowserView`s on mac (different `do_close` result, a layout callback, CEF calls instead of OS calls). Deferred to M2 together with `primary_modifier`: M1 only moved the Win32 helpers out (see M1).
- Agent and launch servers: M1 moved them whole into `agent/windows.rs` and `launch/windows.rs`. M2 writes the Unix-socket versions and only then extracts the shared line-protocol loop (`serve`), if the two really share it.
- `inertial-taskmgr`: `sys/windows.rs` + `sys/macos.rs` behind the unchanged `Sampler` / `ProcSample` / `SystemSample` API.
- Dependencies: `windows-sys`/`windows` move under `[target.'cfg(windows)'.dependencies]`; mac adds `objc2`, `objc2-app-kit`, `objc2-foundation` (cef-rs already pulls `objc2`) and `libc`. No other new crates.

## Milestones

Each milestone is one PR, green on Windows CI before merge.

### M0. Spike: tab embedding on macOS (done, 2026-12-06)
Code and logs: `spike/macos-embed/` (standalone crate, same cef-rs `158.0.0+158.0.6`). Run on macOS 27.3, Apple silicon.

**The Windows approach does not work on macOS.** Tabs as native child views of the Views window (`set_as_child`):
- CEF silently downgrades them to Alloy style: `browser_host_create.cc` disables Chrome style for any browser with a native parent on macOS (CEF issue #3294).
- Mouse input never reaches them. `hitTest:` over a tab returns the window's `BridgedContentView`, and real clicks on a tab focused the UI view instead.
- Smaller findings: the creation rect is taken in bottom-left coordinates; `WindowInfo.hidden` is ignored; `do_close = 0` closes the whole window (same as the Windows workaround in `detach_child`); with `do_close = 1` the app must `removeFromSuperview` itself.

**Chrome-style tabs cannot share a window with the UI on macOS.** An Alloy window rejects Chrome-style `BrowserView`s (`Cannot add Chrome style BrowserView to Alloy style Window`); a Chrome window with the Alloy UI view already in it rejected every Chrome-style tab, the first included (`Cannot add multiple Chrome style BrowserViews`). CEF's check (`browser_view_impl.cc`) allows one Chrome-style `BrowserView` per window at most; adding a Chrome tab before the UI view was not tried, but one per window cannot hold many tabs either way. Same result as child views and as overlays.

**Working path: Alloy-style tabs as Views child `BrowserView`s** in the existing Alloy window, next to the Alloy UI view:
- `browser_view_create` + `window.add_child_view`, then `View::set_bounds` / `set_visible` in top-left DIP coordinates (no Y flip, no DPI scaling).
- The window's layout pass resets child bounds, so tab rects are re-applied in `on_layout_changed` (the UI view's bounds are set there too).
- Closing a tab: `do_close` returns 1, the view is removed with `remove_child_view`, and the last `BrowserView` reference is dropped; then `on_before_close` fires and the window stays. `do_close = 0` closes the whole window.
- Real clicks focus the clicked tab or the UI; typed text lands in the focused input.
- An unpacked MV3 extension loaded with `--load-extension` ran its content script in an Alloy tab.
- Full shutdown is clean (all `on_before_close`, `shutdown()` returns, exit 0).
- Overlays (`add_overlay_view`) also create, move and hide Alloy tabs, but each is a separate child `NSWindow`. Their close path was only run before the `do_close` fix and not retested, so they stay an option for Glance, not for tabs.

**Also learned:**
- No main menu by default (only an empty app menu). Cmd+A/C/V reach the page as key events (`modifiers = 128`, `windows_key_code` filled in) but do not copy or paste: Inertial must install an Edit menu (and Quit) itself.
- Creating a tab takes keyboard focus; the core must give focus back to the active tab or the UI.
- `on_pre_key_event`'s OS event parameter is `*mut u8` on macOS (`*mut MSG` on Windows).

**Not verified:** resizing by dragging the window (layout re-apply was exercised, a live resize was not); overlapping tabs (Glance z-order); Retina scaling (all screenshot runs were on an external non-Retina monitor); whether copy or paste was the step that failed (only the end result was seen); the `inertial://` scheme and `cefQuery` bridge (the spike used `data:` URLs and its helper passes no `App`, which Inertial's helper must); extension popups, action buttons and side panels in Alloy tabs (only content scripts were tested); GPU process health; the sandbox (off).

**Decision (2026-12-06): accepted.** On macOS, tabs are Alloy style hosted as Views child views; Windows keeps Chrome-style native child tabs. Alloy style is expected to lack Chrome's own UI features (extension toolbar/popups/side panel UI, Chrome permission bubbles, Chrome Web Store installs); the spike did not test this, so confirm against CEF's docs. It matters for the SPEC's extension list (Claude and ChatGPT use side panels). Not pursued: one Chrome-style CEF top-level window per tab, attached as a borderless child `NSWindow` (the only route to Chrome-style tabs found, untested).

### M1. Pure refactor, Windows only (done 2026-12-06 on branch `mac-os-port`)
Win32 code moved behind the module split above, no behaviour change:
- `platform`, `watchers`, `agent`: whole files moved to `<module>/windows.rs` (git renames).
- `launch`: URL parsing stays, the launch pipe moved to `launch/windows.rs`.
- `resources`: `sleeping_pids`, `hidden`, `SleepTick` stay; samplers, priority, visibility hook and coverage moved.
- `runtime`: no `windows_sys` imports left; `hidden_child`, `show_child`, `position`, `detach_child`, `visibility_event` live in `runtime/windows.rs`.
- `inertial-cli`: pipe client and SID code in `windows.rs`; other platforms get a "requires Windows" error, as before.
- `inertial-taskmgr`: `ProcSample`, `SystemSample`, `kind_of` stay in `lib.rs`; the Win32 `Sampler` moved; `tests/cost.rs` is `cfg(windows)`.
- `windows`/`windows-sys` are `[target.'cfg(windows)'.dependencies]`.

Checked on macOS: `cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc --features cef/dox -- -D warnings` clean (the `dox` feature skips CEF's download and native build, so the Windows build type-checks on a Mac); `cargo fmt --all --check` clean; 155 `#[test]` functions before and after; a line-level diff against `main` shows only module plumbing, imports and the five runtime helpers; `inertial-sleep`, `inertial-import`, `inertial-cli`, `inertial-taskmgr` now build, test and pass clippy on macOS.

Left Windows-shaped in `runtime.rs` for M2 (the mac tab host replaces them): the unconditional `windows::` call sites; `.window_handle().0.cast()` HWNDs passed to `resources::window_covered`, `platform::PowerNotifications::start` and `platform::bring_to_front`; the `cef::sys::MSG` parameter of `on_pre_key_event`; the hard-coded Ctrl masks in `shortcut()`.

Still needed: Windows CI on the pushed branch (`check` with real tests, `smoke` 16/16, `window.ps1`, boot numbers unchanged).

### M2. macOS compiles and boots
- `cfg` stubs for everything not yet ported; `cargo check --workspace` and `cargo test --workspace` green on mac.
- `LibraryLoader`, `inertial-helper` binary, `CefAppProtocol` app, `.app` via `cef::build_util::mac::bundle` (call `bundle()` with `target/release`; `build_bundle()` only builds debug).
- Window + UI view + active tab, session restore, lazy restore intact.
- Add a `macos-latest` job to `ci.yml`: fmt, clippy `-D warnings`, test.

### M3. Native behaviour
- Tab child views (from M0), visibility/occlusion, focus.
- Shortcuts: Cmd replaces Ctrl (`Cmd+T/W/L/1..9/Shift+T`, `Cmd+Alt+C`, `Cmd+Alt+S`); `Ctrl+Tab` stays Ctrl; Shift+Esc stays. `Cmd+[`/`Cmd+]` are back/forward on mac, so workspace switching moves to `Ctrl+[`/`Ctrl+]` or `Cmd+Alt+←/→` (owner decision).
- Menu bar: App (About, Settings `Cmd+,`, Quit `Cmd+Q` through the existing close path), Edit, View, Window, unless M0 shows Chrome-style already provides it.
- Window chrome: keep the standard titlebar hidden with traffic lights over the sidebar; `ui/` adds `body.platform-mac` and pads the sidebar top so nothing sits under the buttons.
- `ui/`: shortcut labels from a platform map (`⌘T` vs `Ctrl+T`); `ev.ctrlKey` checks in `app.js` use `ev.metaKey` on mac.

### M4. IPC, single instance, default browser
- Unix socket transport for agent + launch, `flock` single instance.
- `CFBundleURLTypes` (http, https) and `CFBundleDocumentTypes` (html, htm, xhtml, pdf as viewer) in `Info.plist`; `application:openURLs:` → `open_external_urls`.
- Port `tests` for `agent.rs` / `launch.rs` / `inertial-cli/tests/pipe.rs` to the socket (they already test the behaviour, only the transport changes).

### M5. Power, memory, resources
IOKit power + Low Power Mode → existing `power` event and `System { on_battery, battery_saver, battery_pct }`; memory-pressure dispatch source → existing low-memory tick; `mem_load_pct` from `host_statistics64`; background priority for sleeping renderers (or dropped, per M0/M5 test).

### M6. Task manager
macOS sampler in `inertial-taskmgr`. GPU columns show `—` on mac in `ui/taskmanager.js` instead of `0 B`.

### M7. Packaging, signing, release
- `scripts/package.sh`: release build, bundle `Inertial.app` (bundle id e.g. `dev.inertial.browser`, owner decision), copy `ui/`, put the `inertial` CLI at `Inertial.app/Contents/MacOS/inertial` (the user symlinks it into `PATH`, or the app offers to).
- Codesign with hardened runtime. Entitlements: main app none beyond defaults; Renderer/GPU helpers `com.apple.security.cs.allow-jit`, `allow-unsigned-executable-memory`, `disable-library-validation` (Chromium needs them). Sign inside-out (framework, helpers, app).
- Notarize (`xcrun notarytool`) and staple; ship a DMG (`hdiutil`).
- `release.yml`: add a `macos-latest` job producing `Inertial-<ver>-arm64.dmg` (and x64 or universal, owner decision) attached to the same release as the Windows installer.

### M8. Tests and bench parity
- `scripts/smoke.sh` doing what `smoke.ps1` does through the `inertial` CLI (cold start fresh/restore, `ready` marker in `inertial.log`, tabs, open, see, close, quit). Add it to the mac CI job.
- `bench`: a mac variant of `bench.ps1` reading RSS/footprint with `ps`/`footprint`; compare against Chrome and Safari.
- Boot target stays < 400 ms to first painted sidebar on a warm disk; the `boot` log lines already exist.

## SPEC.md amendments to land with the port
- Header: "Windows 11 x64 and macOS (Apple silicon, min version TBD)".
- Paths table above; tabs on macOS are Alloy-style Views `BrowserView`s (Chrome-style native children stay on Windows); agent transport (Unix socket on mac); shortcut table with a mac column; GPU metrics not available on mac; GPU preference via `Info.plist`; release section adds the DMG.
- Repo rules still apply to the port: no code comments except `shortcut:` lines; no AI attribution lines in commits.

## Owner decisions needed
1. Apple Developer ID (signing + notarization). Without it the app runs only after the user right-clicks Open / removes quarantine.
2. Minimum macOS version (no lower than CEF 158's own minimum; check its release notes).
3. Architectures: arm64 only, or arm64 + x64 / universal (universal doubles the ~400 MB CEF payload).
4. Workspace shortcut on mac (`Cmd+[`/`]` conflicts with back/forward).
5. Titlebar look: hidden titlebar with traffic lights over the sidebar (suggested) or standard titlebar.
6. Bundle identifier.
7. ~~Tab style on macOS~~: decided 2026-12-06, Alloy-style tabs (M0).

## Risks
- Mac tabs are Alloy style (decided): a mac-only tab host in `runtime.rs`, and extension features beyond content scripts (popups, action buttons, side panels such as Claude's and ChatGPT's) may be missing on mac. Check the SPEC's extension list in M2 once real extensions load.
- `--load-extension` is the only extension path on CEF 158 (no runtime loading); behaviour should match Windows but the owner's real extensions are still unverified on either OS.
- No per-process GPU data on mac weakens the sleep policy's cost signal there; RAM and CPU still drive it.
- Windows can only be verified through GitHub Actions from a Mac; every PR must keep the Windows jobs green.
- The CEF sandbox stays off (as on Windows today); enabling it on mac needs the helper sandbox bootstrap (`cef::sandbox`), a separate task.
