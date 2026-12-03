param(
  [Parameter(Mandatory)][string]$PromptFile,
  [string]$Workdir = (Split-Path $PSScriptRoot -Parent),
  [string]$Name = [IO.Path]::GetFileNameWithoutExtension($PromptFile),
  [ValidateSet('low','medium','high','xhigh')][string]$Effort = 'high',
  [ValidateSet('gemini','codex')][string[]]$Chain = @('gemini','codex')
)
$ErrorActionPreference = 'Continue'
$repo = Split-Path $PSScriptRoot -Parent
$logDir = Join-Path $repo 'handoff\logs'
New-Item -ItemType Directory -Force $logDir | Out-Null
$PromptFile = (Resolve-Path $PromptFile).Path
$limitPattern = 'RESOURCE_EXHAUSTED|quota|rate.?limit|usage limit|\b429\b|exceeded your|out of credits|limit reached|insufficient credits'

foreach ($engine in $Chain) {
  $log = Join-Path $logDir "$Name.$engine.log"
  if ($engine -eq 'gemini') {
    & agy -p "Read the file $PromptFile and follow its instructions exactly." --model "gemini-4-neon-$Effort" --dangerously-skip-permissions --add-dir $Workdir --add-dir (Split-Path $PromptFile) *> $log
  } else {
    Get-Content $PromptFile -Raw | & codex exec --skip-git-repo-check -C $Workdir -c "model_reasoning_effort=`"$Effort`"" - *> $log
  }
  $code = $LASTEXITCODE
  $tail = (Get-Content $log -Tail 25 -ErrorAction SilentlyContinue) -join "`n"
  $limited = $tail -match $limitPattern
  $entry = [ordered]@{ time = (Get-Date).ToString('s'); task = $Name; engine = $engine; exit = $code; limited = $limited; log = $log }
  ($entry | ConvertTo-Json -Compress) | Add-Content (Join-Path $repo 'handoff\ledger.jsonl')
  if ($code -eq 0 -and -not $limited) { Write-Output "OK $engine $log"; exit 0 }
  Write-Output "FALLBACK from $engine (exit $code, limited=$limited) $log"
}
Write-Output "EXHAUSTED all engines for $Name; the calling Claude agent must do this task itself"
exit 75
