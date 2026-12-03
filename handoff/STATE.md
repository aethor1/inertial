STATUS: IN PROGRESS

# Inertial build state

Priority order (functionality first, UI last). Delegate Gemini-first via `scripts/delegate.ps1`.

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Core exe on CEF (`crates/inertial`), CLI (`crates/inertial-cli`) | built, integrating | Codex wrote it; agent pipe was being debugged |
| 2 | Sleep engine + task manager crates | built | sleep policy lost to a 30-min timer in simulation; redesign contest running |
| 3 | Sleep policy redesign (Opus vs Codex vs Gemini, judged on held-out worlds) | running | winner merges into `crates/inertial-sleep` |
| 4 | Integration: wire sleep/taskmgr into core, bridge, release build, `scripts/smoke.ps1` passes | running | measure boot time |
| 5 | Chrome importer (`crates/inertial-import`) | built | wire `extensions.json` loading into core; verify Claude/ChatGPT side panels |
| 6 | Packaging, installer, CI (`scripts/package.ps1`, `installer/`, `.github/`) | built | verify on a release build |
| 7 | Hardening review + fixes (core, libs, CLI) | pending | after integration |
| 8 | Benchmarks (`bench/`) vs Chrome | harness built | run full suite once smoke passes |
| 9 | Arc visual rebuild of `ui/` | LAST | branch `arc-ui`, worktree `../inertial-arc`; no frame around web content; own icons (Lucide), no Arc assets/name |

## Log
- 2026-12-02: spec, repo, parallel build lanes, extra lanes (importer, bench, pages, docs), WIP commit 986b534.
