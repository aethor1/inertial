# Handoff protocol

How Inertial keeps building when an agent runs out of tokens.

## Engine priority
1. **Gemini** (agy, `gemini-4-neon-*`): default for all implementation work.
2. **Codex** (`codex exec`): takes over automatically when Gemini hits a limit or fails.
3. **Claude**: orchestrates, verifies, commits. Does the work itself only when both engines are exhausted (`delegate.ps1` exit code 75).

## Running a task
- Write the task to a prompt file (scope, owned paths, rules, verification steps).
- `powershell -File scripts/delegate.ps1 -PromptFile <file> [-Workdir <path>] [-Effort high]`
- Every attempt is logged to `handoff/ledger.jsonl` and `handoff/logs/<task>.<engine>.log`.
- The caller always verifies the result (build, tests, run) before marking it done.

## Before any agent stops (limit, crash, or done)
- Update `handoff/STATE.md`: task status, what is verified, exact next step, relevant log paths, branch/worktree.
- Leave the tree buildable. If mid-change, either finish it or move it to a branch.
- Commit and push verified work to `main` (no co-author or AI attribution lines).

## Picking work back up
- Read `handoff/STATE.md`, then `SPEC.md`.
- Continue from the first task that is not `done`, in the listed priority order.
- Functionality first, UI polish last.

## Scheduled resume
- Windows Task Scheduler task `Inertial-Resume` runs `scripts/resume.ps1` daily at 04:00 (wakes the PC).
- It skips if the repo was modified in the last 20 minutes (another session is active).
- It unregisters itself once the first line of `handoff/STATE.md` is `STATUS: DONE`.
