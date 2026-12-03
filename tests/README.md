# End-to-end smoke test

`scripts/smoke.ps1` launches a built Inertial against a throwaway profile, drives it only through the agent CLI, and prints a PASS/FAIL table. Exit code is 0 only if every step passes.

## Run

```powershell
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke.ps1
```

| Param | Default | Meaning |
|---|---|---|
| `-Exe` | `target\release\inertial.exe`, else `target\debug\inertial.exe` | browser exe |
| `-Cli` | `inertial-cli.exe` next to `-Exe` | agent CLI |
| `-ProfileDir` | new `%TEMP%\inertial-smoke-xxxxxxxx` | throwaway data root |
| `-ReadyTimeoutSec` | 30 | max wait for the `ready` line |
| `-MaxColdStartMs` | 0 (report only) | adds a row failing if the restore launch's wall time to `ready` exceeds this (SPEC target: 400) |
| `-Keep` | off | keep the profile dir (it is always kept on failure) |

It refuses to run if any process named like `-Exe` is already running, and it only ever kills processes it launched itself (and only if they are still alive at the end).

## Steps

1. Launch on a fresh profile; time from `Start-Process` to the `ready` line.
2. `inertial state` until the pipe answers; `inertial tabs`.
3. `inertial open file:///.../smoke.html` (local page with a random marker); the tab must not be in a visible workspace. `inertial see --tab ID` must contain the marker.
4. `bridge workspace.create` x2, then `workspace.switch/next/prev` checking `activeWorkspace` after each, including wrap in both directions.
5. `bridge tab.new` twice in workspace 1 and once in workspace 2, then `tab.activate` the first one.
6. `inertial taskmgr`: rows of kind `browser`, `ui`, `tab`; the browser row's pid is the launched pid; a row for the agent tab; no negative or missing numeric fields; a `totals` object.
7. `inertial close --tab ID`, wait 1.5 s for the session debounce, `inertial quit`, process must exit within 15 s and `session.json` must exist.
8. Relaunch (timed again), then check: same active workspace and tab, same set of non-Agents tab ids, agent tab gone, exactly one non-Agents tab with `sleep == "live"` and it is the active one.
9. `inertial quit` again.

Task manager and agent-window close run before the restart on purpose: the restore check then covers several workspaces and proves the closed agent tab does not come back.

## Integrator requirements

The spec does not yet define these; the smoke test assumes exactly the following.

- **R1 CLI binary name.** Both `crates/inertial` and `crates/inertial-cli` would emit `inertial.exe` into the same `target` dir. The CLI's `[[bin]]` must be named `inertial-cli` (packaging may rename it to `inertial.exe` in `dist/` if the browser exe is named differently there).
- **R2 `INERTIAL_HOME`.** When set, both the exe and the CLI use it instead of `%LOCALAPPDATA%\Inertial` (profile, session.json, settings.json, sleep-history.json, agent.token, inertial.log). The single-instance mutex and the pipe name must include a hash of it, so a smoke run cannot collide with a real browser session. Do not rely on overriding `LOCALAPPDATA`: `SHGetKnownFolderPath` ignores it.
- **R3 `INERTIAL_AGENT=1`.** Forces the agent pipe on at launch, since a fresh profile may have it off.
- **R4 ready line.** At first painted sidebar the core writes a line ending in `ready` (any logger prefix allowed), optionally followed by the in-process milliseconds since process creation (`ready 212`), to `<data root>\inertial.log` (stdout/stderr also accepted).
- **R5 CLI verbs**, all exit non-zero with a message on error:
  - `inertial state --json` prints the full `State` JSON.
  - `inertial bridge CMD JSON` sends one UI bridge command as if from the UI (e.g. `bridge workspace.next {}`) and applies it before returning.
  - `inertial taskmgr --json` prints one `TaskSnapshot` JSON.
  - `inertial quit` flushes `session.json` and exits the browser (its own exit code is ignored; only the browser exiting counts).
  - `inertial open URL` prints the new tab id as its last output line.
- **R6 hidden workspace.** If the `Agents` workspace appears in `State.workspaces`, it is named exactly `Agents`; `workspace.next/prev` skip it.
- **R7 ids are stable** across restart (restored tabs keep the ids saved in `session.json`).
