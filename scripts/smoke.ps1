param(
    [string]$Exe,
    [string]$Cli,
    [string]$ProfileDir = (Join-Path $env:TEMP ('inertial-smoke-' + [guid]::NewGuid().ToString('N').Substring(0, 8))),
    [int]$ReadyTimeoutSec = 30,
    [int]$MaxColdStartMs = 0,
    [switch]$Keep
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $dist = Join-Path $root 'dist\Inertial'
    if ((Test-Path -LiteralPath (Join-Path $dist 'inertial.exe')) -and (Test-Path -LiteralPath (Join-Path $dist 'bin\inertial.exe'))) {
        $Exe = Join-Path $dist 'inertial.exe'
    }
}
if (-not $Cli -and $Exe -and (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $Exe) 'bin\inertial.exe'))) {
    $Cli = Join-Path (Split-Path -Parent $Exe) 'bin\inertial.exe'
}
if (-not $Exe -or -not $Cli) {
    Push-Location $root
    try {
        $metadataJson = & cargo metadata --format-version 1 --no-deps
        if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed with exit code $LASTEXITCODE" }
        $metadata = $metadataJson | ConvertFrom-Json
    } finally { Pop-Location }
    $binNames = @{}
    foreach ($packageName in 'inertial', 'inertial-cli') {
        $package = $metadata.packages | Where-Object { $_.name -eq $packageName }
        $bins = @($package.targets | Where-Object { $_.kind -contains 'bin' })
        if ($bins.Count -ne 1) { throw "Expected one binary target for $packageName" }
        $binNames[$packageName] = $bins[0].name + '.exe'
    }
    if (-not $Exe) {
        $Exe = Join-Path (Join-Path $metadata.target_directory 'release') $binNames['inertial']
        if (-not (Test-Path -LiteralPath $Exe)) { $Exe = Join-Path (Join-Path $metadata.target_directory 'debug') $binNames['inertial'] }
    }
    if (-not $Cli) { $Cli = Join-Path (Split-Path -Parent $Exe) $binNames['inertial-cli'] }
}

$results = New-Object System.Collections.Generic.List[object]
$procs = New-Object System.Collections.Generic.List[object]
$script:fatal = $null

function Add-Result([string]$Step, [bool]$Ok, [string]$Detail) {
    $results.Add([pscustomobject]@{ Step = $Step; Result = $(if ($Ok) { 'PASS' } else { 'FAIL' }); Detail = $Detail })
}

function Invoke-Step([string]$Name, [scriptblock]$Body, [switch]$Fatal) {
    if ($script:fatal) { Add-Result $Name $false "not run: '$($script:fatal)' failed"; return }
    try {
        $detail = & $Body
        Add-Result $Name $true (($detail | Out-String).Trim())
    } catch {
        Add-Result $Name $false $_.Exception.Message
        if ($Fatal) { $script:fatal = $Name }
    }
}

function Assert([bool]$Cond, [string]$Msg) { if (-not $Cond) { throw $Msg } }

function Wait-Until([scriptblock]$Cond, [string]$Msg, [int]$Ms = 5000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Cond)) {
        if ($sw.ElapsedMilliseconds -gt $Ms) { throw $Msg }
        Start-Sleep -Milliseconds 50
    }
}

function ConvertTo-Arg([string]$a) {
    if ($a -and $a -notmatch '[\s"]') { return $a }
    '"' + (($a -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1') + '"'
}

function Invoke-Cli {
    $psi = New-Object System.Diagnostics.ProcessStartInfo $Cli
    $psi.Arguments = ($args | ForEach-Object { ConvertTo-Arg ([string]$_) }) -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(30000)) { $p.Kill(); throw "inertial $($args -join ' ') timed out" }
    if ($p.ExitCode -ne 0) { throw "inertial $($args[0]) exit $($p.ExitCode): $(($err.Result + $out.Result).Trim())" }
    $out.Result
}

$pipeName = 'inertial-smoke-' + [guid]::NewGuid().ToString('N')

function Invoke-Pipe([string]$Cmd, [hashtable]$Body = @{}) {
    $token = (Get-Content -Raw (Join-Path $ProfileDir 'agent.token')).Trim()
    $req = @{ token = $token; cmd = $Cmd } + $Body
    $pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', $pipeName, [System.IO.Pipes.PipeDirection]::InOut)
    try {
        $pipe.Connect(5000)
        $utf8 = New-Object System.Text.UTF8Encoding $false
        $w = New-Object System.IO.StreamWriter($pipe, $utf8)
        $w.AutoFlush = $true
        $w.Write(($req | ConvertTo-Json -Compress -Depth 8) + "`n")
        $resp = (New-Object System.IO.StreamReader($pipe, $utf8)).ReadLine() | ConvertFrom-Json
    } finally { $pipe.Dispose() }
    if (-not $resp.ok) { throw "pipe ${Cmd}: $($resp.error)" }
    $resp.result
}

function Get-State { Invoke-Pipe 'state' }

function Invoke-Bridge([string]$Command, [hashtable]$Body = @{}) {
    $null = Invoke-Pipe 'bridge' @{ command = (@{ cmd = $Command } + $Body) }
}

function Get-UserWorkspaceIds($s) { @($s.workspaces | Where-Object { $_.name -ne 'Agents' } | ForEach-Object { $_.id }) }

function Get-UserTabs($s) {
    $ids = Get-UserWorkspaceIds $s
    @($s.tabs | Where-Object { $ids -contains $_.workspace })
}

function Assert-Active([string]$Want, [string]$Label) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
        $got = (Get-State).activeWorkspace
        if ($got -eq $Want) { return }
        Start-Sleep -Milliseconds 50
    } while ($sw.ElapsedMilliseconds -lt 3000)
    throw "${Label}: expected $Want, got $got"
}

function Read-Shared([string]$Path) {
    try {
        $fs = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite,Delete')
        try { (New-Object IO.StreamReader $fs).ReadToEnd() } finally { $fs.Dispose() }
    } catch { '' }
}

function Start-Inertial([string]$Tag) {
    $log = Join-Path $ProfileDir 'inertial.log'
    $outFile = Join-Path $ProfileDir "stdout-$Tag.txt"
    $errFile = Join-Path $ProfileDir "stderr-$Tag.txt"
    if (Test-Path $log) { Move-Item -Force $log (Join-Path $ProfileDir "inertial-before-$Tag.log") }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $Exe -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    $null = $p.Handle
    $procs.Add($p)
    $script:proc = $p
    while ($sw.Elapsed.TotalSeconds -lt $ReadyTimeoutSec) {
        $text = (Read-Shared $log) + "`n" + (Read-Shared $outFile) + "`n" + (Read-Shared $errFile)
        $m = [regex]::Match($text, '(?m)\bready(?:[ \t]+(\d+))?[ \t]*\r?$')
        if ($m.Success) {
            $wall = $sw.ElapsedMilliseconds
            $script:readyMs = $wall
            $inproc = if ($m.Groups[1].Success) { ", in-process $($m.Groups[1].Value) ms" } else { '' }
            return "wall $wall ms$inproc, pid $($p.Id)"
        }
        if ($p.HasExited) { throw "exited with code $($p.ExitCode) before ready" }
        Start-Sleep -Milliseconds 5
    }
    throw "no 'ready' line in inertial.log/stdout/stderr within $ReadyTimeoutSec s"
}

function Wait-Pipe {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        try { $s = Get-State; return "$(@($s.workspaces).Count) workspaces, $(@($s.tabs).Count) tabs" }
        catch { if ($sw.ElapsedMilliseconds -gt 15000) { throw "agent pipe not answering: $($_.Exception.Message)" } }
        Start-Sleep -Milliseconds 100
    }
}

function Stop-Inertial {
    Start-Sleep -Milliseconds 1500
    try { $null = Invoke-Pipe 'quit' } catch { }
    Assert ($script:proc.WaitForExit(15000)) 'still running 15 s after quit'
    $name = [IO.Path]::GetFileNameWithoutExtension($Exe)
    Wait-Until { -not (Get-Process -Name $name -ErrorAction SilentlyContinue) } 'CEF child processes still running 10 s after quit' 10000
    Assert (Test-Path (Join-Path $ProfileDir 'session.json')) 'no session.json written'
    "exit code $($script:proc.ExitCode)"
}

$envNames = 'INERTIAL_HOME', 'INERTIAL_AGENT', 'INERTIAL_AGENT_PIPE', 'INERTIAL_AGENT_TOKEN_FILE'
$oldEnv = @{}
foreach ($n in $envNames) { $oldEnv[$n] = [Environment]::GetEnvironmentVariable($n) }
$marker = 'inertial-smoke-' + [guid]::NewGuid().ToString('N')
$page = Join-Path $ProfileDir 'smoke.html'
$pageUrl = ([Uri]$page).AbsoluteUri

try {
    New-Item -ItemType Directory -Force $ProfileDir | Out-Null
    Set-Content -Path $page -Value "<!doctype html><title>$marker</title><p>$marker</p>" -Encoding UTF8
    $env:INERTIAL_HOME = $ProfileDir
    $env:INERTIAL_AGENT = '1'
    $env:INERTIAL_AGENT_PIPE = "\\.\pipe\$pipeName"
    $env:INERTIAL_AGENT_TOKEN_FILE = Join-Path $ProfileDir 'agent.token'

    Invoke-Step 'binaries present, no other instance' {
        Assert (Test-Path $Exe) "missing $Exe"
        Assert (Test-Path $Cli) "missing $Cli"
        $name = [IO.Path]::GetFileNameWithoutExtension($Exe)
        $running = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
        Assert ($running.Count -eq 0) "$name already running (pid $($running.Id -join ',')); close it, smoke never kills what it did not start"
        $Exe
    } -Fatal

    Invoke-Step 'cold start (fresh profile)' { Start-Inertial 'run1' } -Fatal
    Invoke-Step 'agent pipe up' { Wait-Pipe } -Fatal

    Invoke-Step 'cli tabs' {
        $out = Invoke-Cli tabs
        "$(@($out -split "`r?`n" | Where-Object { $_.Trim() }).Count) tabs listed"
    }

    Invoke-Step 'open agent window' {
        $out = Invoke-Cli open $pageUrl
        $script:agentTab = (@($out -split "`r?`n" | Where-Object { $_.Trim() }) | Select-Object -Last 1).Trim()
        Assert ([bool]$script:agentTab) 'open printed no tab id'
        Assert ((Invoke-Cli tabs) -match [regex]::Escape($script:agentTab)) "tab $($script:agentTab) missing from 'inertial tabs'"
        Assert (-not (Get-UserTabs (Get-State) | Where-Object { $_.id -eq $script:agentTab })) 'agent tab landed in a visible workspace'
        "tab $($script:agentTab)"
    }

    Invoke-Step 'see agent tab' {
        Wait-Until { try { $script:seen = Invoke-Cli see --tab $script:agentTab; $script:seen -match $marker } catch { $false } } 'see output never contained the page marker' 10000
        "$($script:seen.Length) chars, marker found"
    }

    Invoke-Step 'create 2 workspaces' {
        $before = (Get-UserWorkspaceIds (Get-State)).Count
        foreach ($n in 'smoke-a', 'smoke-b') {
            Invoke-Bridge 'workspace.create' @{ name = $n; icon = 'S'; theme = @{ accent = '#5b8def'; gradient = @('#1e2a44', '#3b4f7a'); grain = 0; mode = 'dark' } }
        }
        $script:ws = Get-UserWorkspaceIds (Get-State)
        Assert ($script:ws.Count -eq $before + 2) "expected $($before + 2) workspaces, got $($script:ws.Count)"
        "$($script:ws.Count) workspaces"
    }

    Invoke-Step 'workspace next/prev/wrap' {
        $ws = $script:ws
        Invoke-Bridge 'workspace.switch' @{ id = $ws[0] }
        Assert-Active $ws[0] 'switch'
        Invoke-Bridge 'workspace.next'
        Assert-Active $ws[1] 'next'
        Invoke-Bridge 'workspace.prev'
        Assert-Active $ws[0] 'prev'
        Invoke-Bridge 'workspace.prev'
        Assert-Active $ws[-1] 'prev wraps to last'
        Invoke-Bridge 'workspace.next'
        Assert-Active $ws[0] 'next wraps to first'
        'switch, next, prev, both wraps ok'
    }

    Invoke-Step 'seed tabs for restore' {
        $ws = $script:ws
        $script:known = @((Get-State).tabs | ForEach-Object { $_.id })
        $made = foreach ($w in $ws[0], $ws[0], $ws[1]) {
            Invoke-Bridge 'tab.new' @{ url = "$pageUrl#$w"; workspace = $w }
            $new = @((Get-State).tabs | Where-Object { $script:known -notcontains $_.id })
            Assert ($new.Count -eq 1) "tab.new in $w created $($new.Count) tabs"
            Assert ($new[0].workspace -eq $w) "tab.new put tab in $($new[0].workspace), asked $w"
            $script:known += $new[0].id
            $new[0].id
        }
        Invoke-Bridge 'workspace.switch' @{ id = $ws[0] }
        Invoke-Bridge 'tab.activate' @{ id = $made[0] }
        $s = Get-State
        Assert ($s.activeTab -eq $made[0]) "activeTab $($s.activeTab), expected $($made[0])"
        $script:expect = @{ ws = $ws[0]; tab = $made[0]; ids = @(Get-UserTabs $s | ForEach-Object { $_.id } | Sort-Object) }
        "$($script:expect.ids.Count) user tabs, active $($made[0])"
    }

    Invoke-Step 'taskmgr snapshot' {
        $snap = Invoke-Pipe 'taskmgr'
        $rows = @($snap.rows)
        foreach ($k in 'browser', 'ui', 'tab') { Assert (@($rows | Where-Object { $_.kind -eq $k }).Count -gt 0) "no '$k' row" }
        Assert (@($rows | Where-Object { $_.kind -eq 'browser' -and $_.pid -eq $script:proc.Id }).Count -eq 1) "browser row pid is not $($script:proc.Id)"
        Assert (@($rows | Where-Object { @($_.tabIds) -contains $script:agentTab }).Count -gt 0) 'no row for the agent tab'
        Assert ($null -ne $snap.totals) 'no totals'
        foreach ($r in $rows) {
            foreach ($f in 'cpu', 'workingSet', 'privateBytes', 'gpuDedicated', 'gpuShared', 'gpuEngine', 'ioRead', 'ioWrite', 'uptimeSec') {
                Assert ($null -ne $r.$f -and [double]$r.$f -ge 0) "row pid $($r.pid) field $f = '$($r.$f)'"
            }
        }
        "$($rows.Count) rows"
    }

    Invoke-Step 'close agent window' {
        $null = Invoke-Cli close --tab $script:agentTab
        Wait-Until { try { -not ((Invoke-Cli tabs) -match [regex]::Escape($script:agentTab)) } catch { $false } } "tab $($script:agentTab) still listed"
        'closed'
    }

    Invoke-Step 'quit' { Stop-Inertial } -Fatal
    Invoke-Step 'cold start (restore)' { Start-Inertial 'run2' } -Fatal
    if ($MaxColdStartMs -gt 0) {
        Invoke-Step "restore cold start <= $MaxColdStartMs ms" {
            Assert ($script:readyMs -le $MaxColdStartMs) "ready after $($script:readyMs) ms"
            "$($script:readyMs) ms"
        }
    }
    Invoke-Step 'agent pipe up after restart' { Wait-Pipe } -Fatal

    Invoke-Step 'session restore, only active tab live' {
        $s = Get-State
        $e = $script:expect
        Assert ($s.activeWorkspace -eq $e.ws) "activeWorkspace $($s.activeWorkspace), expected $($e.ws)"
        Assert ($s.activeTab -eq $e.tab) "activeTab $($s.activeTab), expected $($e.tab)"
        $tabs = Get-UserTabs $s
        $ids = @($tabs | ForEach-Object { $_.id } | Sort-Object)
        Assert (($ids -join ',') -eq ($e.ids -join ',')) "tabs $($ids -join ',') vs saved $($e.ids -join ',')"
        Assert (-not ($s.tabs | Where-Object { $_.id -eq $script:agentTab })) 'closed agent tab came back'
        $live = @($tabs | Where-Object { $_.sleep -eq 'live' })
        Assert ($live.Count -eq 1 -and $live[0].id -eq $e.tab) "live tabs: $(($live | ForEach-Object { $_.id }) -join ',')"
        "$($ids.Count) tabs restored, 1 live"
    }

    Invoke-Step 'quit after restore' { Stop-Inertial }
}
catch {
    Add-Result 'harness' $false $_.Exception.Message
}
finally {
    $ErrorActionPreference = 'Continue'
    foreach ($p in $procs) {
        if (-not $p.HasExited) {
            cmd /c "taskkill /T /F /PID $($p.Id) >nul 2>&1"
            Add-Result "force-killed pid $($p.Id)" $false 'smoke-launched process still alive at end'
        }
    }
    foreach ($n in $envNames) { [Environment]::SetEnvironmentVariable($n, $oldEnv[$n]) }
}

$failed = @($results | Where-Object { $_.Result -eq 'FAIL' }).Count
$results | Format-Table -AutoSize -Wrap | Out-String -Width 220 | Write-Host
if ($Keep -or $failed) {
    Write-Host "profile kept: $ProfileDir"
} else {
    Start-Sleep -Milliseconds 500
    Remove-Item -Recurse -Force $ProfileDir -ErrorAction SilentlyContinue
}
Write-Host $(if ($failed) { "FAIL ($failed)" } else { 'PASS' })
exit $(if ($failed) { 1 } else { 0 })
