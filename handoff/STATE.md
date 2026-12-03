STATUS: IN PROGRESS

# Inertial build state

Updated 2026-12-03 ~00:08 after wrapping up Codex/Gemini subagents for Claude handoff. Priority: functionality first, UI LAST. Delegate Gemini-first via `scripts/delegate.ps1` (Codex fallback, exit 75 = do it yourself).

## Where things stand
| # | Task | Status | Verified | Next step |
|---|---|---|---|---|
| 1 | Core exe on CEF (`crates/inertial`, binary `inertial-browser.exe`), CLI (`crates/inertial-cli`) | done | builds, 35 + 7 tests pass, window opens with live CEF content | — |
| 2 | Sleep engine + task manager crates | done | 19 sleep + 5 taskmgr tests | — |
| 3 | Integration (sleep/taskmgr wired, bridge, release build) | done | `cargo build --release --workspace`, `cargo test --workspace` green (78/78); `scripts/smoke.ps1` 16/16 PASS prior to hardening; boot 330 ms (restore), ~600 ms (fresh profile) | — |
| 4 | Hardening (workflow `inertial-build`, run wf_cac6f2d6-051) | wrapped up for Claude | `codex:harden` finished `agent.rs` (6 tests) + `model.rs` (atomic writes, quarantine, `load_settings`, `downloading`, 5 tests) before hitting usage limit while patching `runtime.rs` bridge test. Patched that test; `cargo test --workspace` (78/78) and `cargo build --release --workspace` are green. | Address 5 read-only findings from Codex's `runtime.rs` review (unapplied): (1) `ensure`/`on_before_close` discard→wake during async close, (2) `nav.go`/`on_after_created` nav during pending creation, (3) pending marker for initial UI creation in shutdown predicate, (4) `on_media_access_change` wake newly protected tabs, (5) startup still probes extension manifests before window creation. Check `agy:harden-ui` (`ui/` only has `bridge.js` wiring) and `opus:harden-libs`, then run `scripts/package.ps1` and `scripts/smoke.ps1`. |
| 5 | Sleep policy redesign contest (run wf_7c2e118b-98b) | ready for judge | All 3 worktrees pass `cargo test --release -p inertial-sleep` (wt1: 14+2, wt2: 24+2, wt3: 22+2) and kept simulator lines 1–395 identical to main. Default seed (0x1be771a1): wt1 5.44 GB / 751 regrets / 20k CPU-s; wt2 5.08 GB / 974 regrets / 16.7k CPU-s; wt3 5.39 GB / 712 regrets / 15.6k CPU-s. wt1 still misses timer 60m on seed 2. | Judge the 3 worktrees under `.claude/worktrees/wf_7c2e118b-98b-{1,2,3}` (compare sweeps on unseen seeds/world variants), merge the winner into `crates/inertial-sleep`, keep SPEC.md public API, wire `aggressiveness` to the settings slider, then remove the 3 worktrees. |
| 6 | Uncommitted work | pending | — | After 4 and 5 are green: commit everything (integration, packaging, importer, bench, docs, pages, sleep winner) and push to origin main. No Co-Authored-By/AI lines. |
| 7 | Chrome extension import wired into core | pending | importer crate works read-only (11 tests); found: Default = Claude, ChatGPT, Duey, Duolingo Lazy, Chrome Remote Desktop; Profile 3 = Search by Image (disabled there), Webex | Make core load `%LOCALAPPDATA%\Inertial\extensions.json` entries at startup (Chrome-style CEF), add `extensions.list/import` bridge commands used by `ui/pages/extensions.html`. Verify Duolingo Lazy loads and test whether Claude/ChatGPT side panels and native messaging work; document what does not. Never import Profile 1 (school-managed). Do not run `inertial-import run` on the owner's real data without the owner's OK; test with `INERTIAL_DATA_DIR` pointed at a temp dir. |
| 8 | Wire built-in pages (`ui/pages/*`: newtab, sleeping, error, extensions, agents) | pending | pages render against mock | Hook them up in core per `ui/pages/README.md` (sleeping placeholder for discarded tabs, `agent.status`). |
| 9 | Agent skill install | pending | `integrations/claude-code/SKILL.md`, `integrations/codex/AGENTS.md` written | Verify the commands in them match the real CLI; do not install into the owner's ~/.claude without asking. |
| 10 | Benchmarks | harness ready (`bench/bench.ps1`) | Chrome 10-tab dry run OK; Edge not installed | Run Inertial vs Chrome at 10/50 tabs plus the 5-minute sleep-settle case; write `bench/results/<date>.md`; scrub machine name. |
| 11 | Release | pending | package.ps1 produced dist/Inertial (424 MiB debug) | Tag v0.1.0 only after 4-8 are green and the owner has seen it; CI builds the installer. Ask before tagging. |
| 12 | Arc visual rebuild of `ui/` | LAST | Arc scout started then paused; nothing ported | Branch `arc-ui`, worktree `C:\Users\azmel\inertial-arc` (based on 986b534; rebase onto main first). Rebuild the UI to match Arc's layout: original CSS, Lucide icons, no Arc assets/name, NO frame/border around the web content. Gemini drives, Codex fallback. Keep the bridge protocol and every existing feature. |

## Facts a fresh agent needs
- Owner wants every agent busy, the whole team used, and Gemini first.
- No code comments anywhere (only `shortcut:` lines).
- agy ignores stdin: pass a short `-p` telling it to read a prompt file (delegate.ps1 already does this).
- codex outside a git repo needs `--skip-git-repo-check` (delegate.ps1 has it).
- Use a separate `CARGO_TARGET_DIR` per parallel lane to avoid lock contention.
- Only kill processes you started.

## Log
- 2026-12-02: spec, repo, parallel lanes, extra lanes (importer, bench, pages, docs), WIP commit 986b534, handoff protocol 7dfe538, integration green with smoke 16/16.
