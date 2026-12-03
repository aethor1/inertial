STATUS: IN PROGRESS

# Inertial build state

Updated 2026-12-02 ~23:45 by the orchestrating Claude session. Priority: functionality first, UI LAST. Delegate Gemini-first via `scripts/delegate.ps1` (Codex fallback, exit 75 = do it yourself).

## Where things stand
| # | Task | Status | Verified | Next step |
|---|---|---|---|---|
| 1 | Core exe on CEF (`crates/inertial`, binary `inertial-browser.exe`), CLI (`crates/inertial-cli`) | done | builds, 24 + 7 tests pass, window opens with live CEF content | — |
| 2 | Sleep engine + task manager crates | done | 18 sleep + 5 taskmgr tests | — |
| 3 | Integration (sleep/taskmgr wired, bridge, release build) | done | `cargo build --release --workspace`, `cargo test --workspace` green; `scripts/smoke.ps1` 16/16 PASS; boot 330 ms (restore), ~600 ms (fresh profile) | — |
| 4 | Hardening (workflow `inertial-build`, run wf_cac6f2d6-051) | running when this was written | — | Check whether `codex:harden` (crates/inertial), `opus:harden-libs` (sleep/taskmgr/cli/scripts/installer/.github) and `agy:harden-ui` finished. Then rerun: `cargo build --release --workspace`, `cargo test --workspace`, `scripts/package.ps1`, `scripts/smoke.ps1`. Fix anything red. |
| 5 | Sleep policy redesign contest (run wf_7c2e118b-98b) | judge running | Codex and Gemini entries both claim Pareto dominance over every timer (15m-4h) on seeds 1-3; Opus entry misses on seed 2 | If the judge did not merge: compare the three worktrees under `.claude/worktrees/wf_7c2e118b-98b-{1,2,3}` (they branch from b93d4fe, so diff `crates/inertial-sleep` against main, not git diff), run `cargo run --release --example simulate -p inertial-sleep` sweeps on unseen seeds/world variants, merge the best into `crates/inertial-sleep`, keep the public API from SPEC.md, wire any new `aggressiveness` field to the settings slider. Then remove those worktrees. |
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
