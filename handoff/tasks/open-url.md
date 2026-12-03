# Task: open URLs passed on the command line (default-browser support)

Workdir: C:\Users\azmel\inertial-url (git worktree of the Inertial browser: Rust shell around CEF, Windows 11). Read SPEC.md, crates/inertial/src/runtime.rs (`run()`), crates/inertial/src/platform.rs (`SingleInstance`), crates/inertial/src/model.rs (`tab.new` command) and installer/inertial.iss first.

The installer registers `inertial.exe "%1"` as the handler for http/https URLs and .htm/.html files, but today command-line arguments are ignored: `inertial.exe https://example.com` just opens the restored session / new tab page, and a second launch only focuses the existing window.

Implement:
1. Parse non-switch arguments (skip anything starting with `-` and anything CEF adds to subprocess command lines; only the browser process matters). Accept http/https/file URLs, and existing local file paths (convert to a proper `file:///` URL). Ignore everything else, including `javascript:` and `inertial://` (keep the model's javascript: rejection).
2. First instance: after the session loads and before the first browser is created, open each URL as a new active tab in the active workspace (last one active). Only the active tab may get a live browser at startup (lazy restore must stay intact).
3. Already running: forward the URLs to the running instance, which opens them as new tabs and brings its window to the front. Pick the simplest robust IPC that needs no network port and is limited to the current user (e.g. WM_COPYDATA to the main window, or a per-user named pipe with the same DACL approach as the agent pipe in agent.rs but independent of the agent toggle and token). The second process must exit quickly and must not start CEF.
4. Unit tests for the argument parsing/normalization.

Rules:
- NO code comments. Only allowed form: `// shortcut: <limit>, <when to upgrade>`.
- No new dependencies unless unavoidable. Keep existing structure.
- Do not commit or push. Do not kill processes you did not start. Use a temp `INERTIAL_DATA_DIR` for any live run.
- `$env:CARGO_TARGET_DIR = "C:\Users\azmel\inertial-url\target"`.

Verification (must pass):
- `cargo test --workspace`, `cargo build --release --workspace`
- `powershell -File scripts\smoke.ps1 -Exe target\release\inertial-browser.exe -Cli target\release\inertial.exe` stays 16/16.
- Live check with a temp INERTIAL_DATA_DIR: launch with a URL and confirm via `inertial tabs` (set INERTIAL_AGENT=1) that it is the active tab; then launch a second time with another URL and confirm the running instance opened it and the second process exited. Close only what you started.
Final message: what you did, the IPC choice, and the test results.
