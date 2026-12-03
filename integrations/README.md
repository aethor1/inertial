# Agent Integrations

Inertial includes ready-to-use instruction files for Claude Code and Codex so terminal agents can drive the browser via the `inertial` CLI with minimal token usage.

## Prerequisites

1. `inertial` (`crates/inertial-cli`) is built and available on your `PATH`.
2. Inertial is running with agent control turned on (toggle in the sidebar menu or in settings). When agent control is off, the named pipe is closed.

## Claude Code

Copy [SKILL.md](claude-code/SKILL.md) to `~/.claude/skills/inertial-browser/SKILL.md`.

PowerShell one-liner (run from the repository root):

```powershell
New-Item -ItemType Directory -Force -Path "$HOME\.claude\skills\inertial-browser" | Out-Null; Copy-Item "integrations\claude-code\SKILL.md" "$HOME\.claude\skills\inertial-browser\SKILL.md"
```

## Codex

Append [AGENTS.md](codex/AGENTS.md) to your global `~/.codex/AGENTS.md` or to a project's `AGENTS.md`.

Global PowerShell one-liner (run from the repository root):

```powershell
New-Item -ItemType Directory -Force -Path "$HOME\.codex" | Out-Null; Get-Content "integrations\codex\AGENTS.md" | Add-Content "$HOME\.codex\AGENTS.md"
```

For a single repository, append it to that project's `AGENTS.md` instead:

```powershell
Get-Content "integrations\codex\AGENTS.md" | Add-Content "AGENTS.md"
```
