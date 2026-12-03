STATUS: IN PROGRESS

# Inertial build state

Updated 2026-12-03 ~00:08 after wrapping up Codex/Gemini subagents for Claude handoff. Priority: functionality first, UI LAST. Delegate Gemini-first via `scripts/delegate.ps1` (Codex fallback, exit 75 = do it yourself).

## Where things stand
| # | Task | Status | Verified | Next step |
|---|---|---|---|---|
| 1 | Core exe on CEF (`crates/inertial`, binary `inertial-browser.exe`), CLI (`crates/inertial-cli`) | done | builds, 35 + 7 tests pass, window opens with live CEF content | — |
| 2 | Sleep engine + task manager crates | done | 19 sleep + 5 taskmgr tests | — |
| 3 | Integration (sleep/taskmgr wired, bridge, release build) | done | `cargo build --release --workspace`, `cargo test --workspace` green (78/78); `scripts/smoke.ps1` 16/16 PASS prior to hardening; boot 330 ms (restore), ~600 ms (fresh profile) | — |
| 4 | Hardening | done (c9b8c4a, merged 2cd7236) | Earlier: agent.rs + model.rs hardening. This session Gemini fixed runtime.rs findings 1-4 (lifecycle generations for wake-during-close, pending-creation navigation, `Lifecycle::can_quit` with ui_pending, media-access wake emits state) with 5 new unit tests; finding 5 verified not-a-bug (no manifest probing before window creation). `cargo test --workspace` green (inertial 40 tests), package.ps1 + smoke 16/16 on dist (cold 1.7 s fresh / 530 ms restore). | — |
| 5 | Sleep policy redesign contest | done (c72de9c) | Judged on 10 unseen seeds + aggressiveness sweep vs timer sweep. wt3 frontier beats every timer at matched RAM (3.76 GB: 1380 regrets vs timer 30m 2118 at 3.85 GB; CPU 5-6x lower) and beats wt1/wt2 at every RAM level. None meets the strict "half regrets AND <= RAM vs timer 30m" bar, so that simulator test stays ignored. Merged wt3 with overflow hardening (saturating_add + corrupt-history test); `sleepAggressiveness` maps relaxed 0.3 / balanced 0.5 / aggressive 0.7. Workspace tests green, smoke 16/16. Contest worktrees removed. | — |
| 6 | Uncommitted work | done (17bf240) | committed and pushed | — |
| 7+8 | Chrome extensions + built-in pages wired into core | done (9b0e50e, merged 48d4157) | Gemini: `extensions.rs` index (`extensions.json` + `settings.unpackedExtensions`) loaded via `--load-extension` (CEF 158 Chrome-style has no runtime LoadExtension, so toggle/remove/load/import reply `restartRequired:true`); `extensions.list/toggle/remove/loadUnpacked/import` (Default profile only, never Profile 1); `inertial://newtab|extensions|agents|sleeping|error` pages, sleeping placeholder for discarded tabs, error page on main-frame load errors and renderer crashes, `agent.status` with 50-entry command log; bridge only for trusted inertial:// frames. Claude review found and fixed an XSS path (web page links to `inertial://error?url=javascript:` then Retry runs JS with bridge access): scheme now DISPLAY_ISOLATED and model rejects `javascript:` in nav.go/tab.new/glance.open (test added). 98/98 tests, package + smoke 16/16 (cold 1.6 s fresh / 527 ms restore). Test MV3 content-script extension loaded live from a temp profile (per Gemini). | NOT verified: the owner's real extensions (Claude, ChatGPT side panels, native messaging, Duolingo Lazy, Search by Image, Duey) because importing needs the owner's OK. Owner: open `inertial://extensions`, click Import from Chrome, restart, and report what breaks. |
| 9 | Agent skill install | done (b4690e4) | Docs match `inertial --help` (added `--timeout-ms`, `cdp --tab`). Packaged CLI is now `dist\Inertial\bin\inertial.exe`; installer has an "Add the inertial agent CLI to PATH" task (adds/removes `{app}\bin` in HKCU Path). Inno script not compiled locally (no ISCC); CI compiles it. Skill NOT installed into ~/.claude (needs owner OK). | Owner: copy `integrations/claude-code/SKILL.md` into `~/.claude/skills/inertial-browser/` if wanted. |
| 10 | Benchmarks | harness ready (`bench/bench.ps1`) | Chrome 10-tab dry run OK; Edge not installed | Run Inertial vs Chrome at 10/50 tabs plus the 5-minute sleep-settle case; write `bench/results/<date>.md`; scrub machine name. |
| 11 | Release | pending | package.ps1 produced dist/Inertial (424 MiB debug) | Tag v0.1.0 only after 4-8 are green and the owner has seen it; CI builds the installer. Ask before tagging. |
| 12 | Arc visual rebuild of `ui/` | committed on branch `arc-ui` (4a288fb), merge pending | Gemini rebuilt the chrome as one sidebar (nav controls + host pill on top, Ctrl+L/Ctrl+T centered command bar, 3-col Essentials tiles, pinned/folders/divider/tabs, space icons + tools at bottom), Lucide-style icons, no Arc name/assets, contentRect flush (x=sidebar width, y=0, full height). Claude removed the 1px sidebar edge line so nothing borders the web content. Checked against mock in headless Chrome: 0 console errors; screenshots in `C:\Users\azmel\inertial-arc\handoff-shots\` (not committed). | Merge `arc-ui` into main after the bench run finishes, package + smoke, launch the real exe once and screenshot the window to confirm the flush content edge, then remove the worktree. |

## Facts a fresh agent needs
- Owner wants every agent busy, the whole team used, and Gemini first.
- No code comments anywhere (only `shortcut:` lines).
- agy ignores stdin: pass a short `-p` telling it to read a prompt file (delegate.ps1 already does this).
- codex outside a git repo needs `--skip-git-repo-check` (delegate.ps1 has it).
- Use a separate `CARGO_TARGET_DIR` per parallel lane to avoid lock contention.
- Only kill processes you started.

## Log
- 2026-12-03 04:00 session: checkpoint 17bf240; sleep contest judged, wt3 merged (c72de9c); runtime.rs hardening delegated to Gemini in worktree C:/Users/azmel/inertial-harden (branch harden-runtime), prompt handoff/tasks/harden-runtime.md.
- 2026-12-02: spec, repo, parallel lanes, extra lanes (importer, bench, pages, docs), WIP commit 986b534, handoff protocol 7dfe538, integration green with smoke 16/16.
