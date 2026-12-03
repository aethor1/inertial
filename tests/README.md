# End-to-end smoke test

`scripts/smoke.ps1` launches a built Inertial against a throwaway profile, drives it through the agent pipe and the `inertial` CLI, and prints a PASS/FAIL table. The exit code is 0 only if every step passes.

## Run

```powershell
cargo build --release
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke.ps1
```

| Param | Default | Meaning |
|---|---|---|
| `-Exe` | `dist\Inertial\inertial.exe` if it was packaged, otherwise the browser binary from `cargo metadata` (`target\release\inertial-browser.exe`, else `target\debug`) | browser exe |
| `-Cli` | the CLI binary next to `-Exe` (`inertial.exe` in `target`, `bin\inertial.exe` in `dist`) | agent CLI |
| `-ProfileDir` | a new `%TEMP%\inertial-smoke-xxxxxxxx` | throwaway data root |
| `-ReadyTimeoutSec` | 30 | how long to wait for the `ready` line |
| `-MaxColdStartMs` | 0 (report only) | adds a row that fails if the restore launch takes longer than this, wall clock to `ready` (SPEC target: 400) |
| `-Keep` | off | keep the profile dir (it is always kept on failure) |

The script refuses to run if a process with the browser exe's name is already running. It only kills processes it launched itself, and only if they are still alive at the end.

## Steps

1. Launch on a fresh profile and time from `Start-Process` to the `ready` line.
2. Send the pipe `state` request until it answers, then run `inertial tabs`.
3. `inertial open file:///.../smoke.html` opens a local page with a random marker.
   - The new tab must not be in a visible workspace.
   - `inertial see --tab ID` must contain the marker.
4. Create two workspaces through the bridge (`workspace.create`). Then check `activeWorkspace` after each `workspace.switch`, `workspace.next` and `workspace.prev`, including wrapping in both directions.
5. Through the bridge, `tab.new` twice in workspace 1 and once in workspace 2, then `tab.activate` the first one.
6. Pipe `taskmgr` must return:
   - rows of kind `browser`, `ui` and `tab`
   - a browser row whose pid is the launched pid
   - a row whose `tabIds` include the agent tab
   - no negative or missing numeric fields
   - a `totals` object
7. `inertial close --tab ID`, then wait 1.5 s for the session debounce. Send pipe `quit`. The browser must exit within 15 s, every process with the same exe name must be gone within 10 s, and `session.json` must exist.
8. Relaunch (timed again), then check:
   - the active workspace and active tab are the same as before
   - the set of tab ids outside the Agents workspace is the same
   - the agent tab is gone
   - exactly one of those tabs has `sleep == "live"`, and it is the active one
9. Send pipe `quit` again.

The task manager check and the agent-window close run before the restart on purpose. The restore check then covers several workspaces and proves that the closed agent tab does not come back.

## Hooks the browser provides for this

- **Isolation.** The smoke run cannot touch a real session:
  - `INERTIAL_HOME` replaces `%LOCALAPPDATA%\Inertial` as the data root.
  - `INERTIAL_AGENT_PIPE` and `INERTIAL_AGENT_TOKEN_FILE` override the pipe name and the token path, in both the browser and the CLI.
  - The single-instance mutex is still per user, which is why the script refuses to run next to a live browser.
- **`INERTIAL_AGENT=1`** forces the agent pipe on at launch.
- **Ready line.** Once the sidebar has rendered and painted the first `state`, the browser appends `ready <ms since process creation>` to `<data root>\inertial.log`.
- **Extra pipe requests**, one JSON line each, with the same token as the CLI:
  - `state` returns the full `State`.
  - `bridge {command:{cmd,...}}` runs one UI bridge command.
  - `taskmgr` returns one `TaskSnapshot`. Tab rows also carry `tabIds`, because tabs on the same site share a renderer under `--process-per-site`.
  - `quit` closes the window. The session is saved on close.
- **Tab ids stay the same across restarts**: restored tabs keep the ids saved in `session.json`.
- **The hidden Agents workspace** is never serialized into `State.workspaces`, and `workspace.next` and `workspace.prev` skip it.
