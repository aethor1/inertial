# Agent Control

Inertial exposes a local automation interface for terminal coding agents (such as Claude Code and Codex) through the `inertial` CLI (`crates/inertial-cli`). The transport is JSON lines over a local Windows named pipe, and the CLI prints compact text so agents spend minimal tokens driving the browser.

## Security Model

- **Local named pipe only**: the browser process serves `\\.\pipe\inertial-agent-<user SID>`. No TCP port is opened, so web pages and remote hosts on the network cannot reach the interface.
- **Per-user DACL**: the pipe's discretionary access control list allows connections only from the current Windows user.
- **Per-launch auth token**: clients must authenticate with the token stored at `%LOCALAPPDATA%\Inertial\agent.token`. The token is 32 random bytes encoded as hex and is regenerated on every browser launch.

## Protocol

- Wire format: one JSON request per line, one JSON response per line over the named pipe.
- The `inertial` CLI wraps this protocol with compact text output by default (or `--json` when structured output is needed).

## Agent Window Behavior

- Running `inertial open URL` (with optional `--new-window`) opens an agent-owned window inside the hidden `Agents` workspace and prints its tab ID.
- Agent windows **never steal focus** from your active window or tab.
- Agent-owned tabs are **exempt from tab sleeping** while agent-owned.
- Agents clean up with `inertial close --tab ID` or `inertial close --all-agent`.

## Turning Agent Control On or Off

- Toggle agent control from the **sidebar menu** or **settings** (`agent.toggle {enabled}`).
- When turned **off**, the named pipe is closed and the CLI cannot connect.

## What This Does Not Protect Against

Be clear about the threat boundary: **any process running as the same Windows user that can read `%LOCALAPPDATA%\Inertial\agent.token` can connect to the pipe and control the browser**—including navigating tabs, reading page text, capturing screenshots, evaluating JavaScript (`inertial eval`), and sending raw Chrome DevTools Protocol commands (`inertial cdp`).

Agent control isolates the browser from web pages, remote network callers, and other Windows user accounts on the machine. It does **not** protect against untrusted local software already running under your own Windows account. If you do not want local processes under your account to automate Inertial, leave agent control turned off.
