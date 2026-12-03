# Task: harden crates/inertial/src/runtime.rs

Workdir: C:\Users\azmel\inertial-harden (a git worktree of the Inertial browser, Rust + CEF, Windows).
Read SPEC.md first for context. Owned paths: crates/inertial/src/runtime.rs and test code only. Touch other files only if a fix strictly needs it.

Fix these 5 findings from a code review of runtime.rs (verify each against the code first; if one is not actually a bug, say so in your final message and skip it):
1. `ensure` / `on_before_close`: a tab discarded and then woken while its browser is still closing asynchronously can end up in a bad state (wake must not race the async close; the new browser must be created only after the old one is gone, or the close must not clobber the new browser's bookkeeping).
2. `nav.go` / `on_after_created`: a navigation issued while the browser for that tab is still pending creation must not be lost or applied to the wrong browser (see `pending_urls`).
3. The shutdown predicate must account for a pending marker for the initial UI browser creation, so the app cannot decide to quit before the UI browser exists.
4. `on_media_access_change`: tabs that become protected (capturing media) must be woken back to Live immediately if they are throttled/frozen.
5. Startup still probes extension manifests before window creation; move that work after first paint (SPEC "Startup path": only window + UI view + active tab before first paint).

Rules:
- NO code comments at all. Only allowed form: `// shortcut: <limit>, <when to upgrade>`.
- No new dependencies. Keep the existing structure and the bridge protocol.
- Add a unit test per finding where it can be tested without CEF (pure bookkeeping logic); skip where it needs a live CEF.
- Do not run the inertial exe, do not commit, do not push.
- Use `$env:CARGO_TARGET_DIR = "C:\Users\azmel\inertial-harden\target"`.

Verification (must pass before you finish):
- `cargo test --workspace`
- `cargo build --release --workspace`
Final message: list each finding as fixed / not-a-bug / skipped with one line why, and the test results.
