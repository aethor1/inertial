You are resuming the Inertial browser build autonomously while the owner is away. Repo: C:\Users\azmel\inertial.

1. Read handoff/PROTOCOL.md, handoff/STATE.md and SPEC.md.
2. Work through STATE.md in priority order: functionality first, the Arc UI rebuild last.
3. Delegate implementation Gemini-first with scripts/delegate.ps1 (it falls back to Codex automatically; exit code 75 means both are out of tokens, so do the task yourself). Use a workflow to run independent lanes in parallel when it helps.
4. Verify every result yourself (cargo build/test, scripts/smoke.ps1). After each verified milestone, commit and push to origin main with no Co-Authored-By or AI attribution lines.
5. Never kill processes you did not start. Stop any server or node process you start.
6. Before you stop for any reason, update handoff/STATE.md (status, verified items, exact next step). When every task is done, make the first line of STATE.md read: STATUS: DONE
