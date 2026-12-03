$repo = Split-Path $PSScriptRoot -Parent
Set-Location $repo
$state = Join-Path $repo 'handoff\STATE.md'
if ((Get-Content $state -TotalCount 1) -eq 'STATUS: DONE') {
  Unregister-ScheduledTask -TaskName 'Inertial-Resume' -Confirm:$false
  exit 0
}
$recent = Get-ChildItem $repo -Recurse -File -ErrorAction SilentlyContinue |
  Where-Object { $_.FullName -notmatch '\\(target|\.git|handoff\\logs)\\' } |
  Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($recent -and $recent.LastWriteTime -gt (Get-Date).AddMinutes(-20)) { exit 0 }
$logDir = Join-Path $repo 'handoff\logs'
New-Item -ItemType Directory -Force $logDir | Out-Null
$log = Join-Path $logDir ("resume-{0}.log" -f (Get-Date -Format 'yyyyMMdd-HHmm'))
& claude -p (Get-Content (Join-Path $repo 'handoff\RESUME_PROMPT.md') -Raw) --dangerously-skip-permissions --fallback-model claude-sonnet-5-5 *> $log
