# Task: wire Chrome extensions and built-in pages into the Inertial core

Workdir: C:\Users\azmel\inertial-ext (git worktree of the Inertial browser: Rust shell around CEF, Chrome-style runtime, Windows 11).
Read SPEC.md, ui/pages/README.md, crates/inertial-import/src/lib.rs (the `run`/`list_extensions` API and the `extensions.json` index format) and crates/inertial/src/runtime.rs before you change anything.

## Part A: extensions (STATE task 7)
- At startup, AFTER first paint (never before window creation), load every `enabled: true` entry from `%LOCALAPPDATA%\Inertial\extensions.json` (respect `INERTIAL_DATA_DIR`, see `data_dir()`), plus the existing `settings.unpackedExtensions` paths. Chrome-style CEF: use whatever this CEF version actually supports (check whether `--load-extension` still works in this Chromium version; if it is gated behind a feature such as `DisableLoadExtensionCommandLineSwitch`, disable that feature). Skip entries whose path is missing and log why.
- Bridge commands used by ui/pages/extensions.js: `extensions.list` (reply + emit `extensions` event with `[{id,name,version,enabled,icon,path}]`), `extensions.toggle {id, enabled}`, `extensions.remove {id}` (remove from the index and delete only the copy under the Inertial data dir, never anything else), `extensions.loadUnpacked` (folder picker via CEF RunFileDialog, then append to the index), `extensions.import` (call `inertial_import::run` for the Chrome "Default" profile into the Inertial data dir; NEVER import "Profile 1", it is school-managed). Changes that need a restart to take effect must say so in the reply (e.g. `{restartRequired:true}`).
- Do NOT run an import against the owner's real Chrome data and do not touch the owner's real `%LOCALAPPDATA%\Inertial`. Tests must use a temp dir via `INERTIAL_DATA_DIR` and the importer's fixture style.

## Part B: built-in pages (STATE task 8)
Pages live in ui/pages and are served by the `inertial://` scheme (crates/inertial/src/scheme.rs). Hook them up per ui/pages/README.md:
- New tab: `tab.new` with no url opens the newtab page.
- Discarded tabs: when a discarded (sleeping) tab is shown without a live browser, show `sleeping.html?url=&title=&favicon=&id=`; its Restore action / auto-wake sends `tab.wake {id}` which must recreate the real page at the original url (the placeholder url must never be saved to session.json as the tab url).
- Load errors: on main-frame load errors show `error.html?code=&url=&id=`; Retry navigates to the original url. Do not replace the tab's saved url with the error page url.
- `agent.status` command (reply + emit `agent` event) with `{enabled, pipe, windows:[{tabId,title,url}], commands:[{ts,cmd,tab?,ok?}]}`, keeping the last 50 agent commands in memory.
- Make sure the pages' `window.inertial` bridge works inside tabs that show inertial:// pages (they include ../mock.js only as a fallback; the real bridge must win when present) and that ordinary web pages do NOT get access to the bridge.

## Rules
- NO code comments at all. Only allowed form: `// shortcut: <limit>, <when to upgrade>`.
- No new dependencies unless unavoidable; keep the existing structure, naming and bridge protocol.
- Add unit tests for pure logic (index read/write/toggle/remove, url mapping for placeholder/error pages, command log ring buffer). Use temp dirs.
- Do not commit or push. Do not kill processes you did not start.
- Use `$env:CARGO_TARGET_DIR = "C:\Users\azmel\inertial-ext\target"`.

## Verification (must pass before you finish)
- `cargo test --workspace`
- `cargo build --release --workspace`
- `powershell -File scripts\smoke.ps1 -Exe target\release\inertial-browser.exe -Cli target\release\inertial.exe` (uses a temp profile; it must stay 16/16 PASS)
Final message: what works, what you could not verify (e.g. whether Claude/ChatGPT side panels or native messaging work in CEF), and test results.
