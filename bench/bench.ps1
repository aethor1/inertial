[CmdletBinding()]
param(
    [ValidateSet('Inertial', 'Chrome', 'Edge')][string[]]$Targets = @('Inertial', 'Chrome', 'Edge'),
    [ValidatePattern('^(All|[1-9][0-9]*)$')][string[]]$Tabs = @('10', '50', '150'),
    [string]$UrlFile,
    [ValidateRange(1, 100)][int]$StartRuns = 3,
    [ValidateRange(0, 86400)][double]$SettleSeconds,
    [ValidateRange(1, 86400)][double]$IdleSeconds = 60,
    [ValidateRange(0, 86400)][double]$SleepSettleSeconds = 300,
    [string]$ChromeExe,
    [string]$EdgeExe,
    [string]$InertialExe,
    [string]$InertialCli,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$customSettle = $PSBoundParameters.ContainsKey('SettleSeconds')
$invariant = [Globalization.CultureInfo]::InvariantCulture
$utf8 = New-Object Text.UTF8Encoding($false)
if (-not $UrlFile) { $UrlFile = Join-Path $PSScriptRoot 'urls.txt' }
$urlsPath = (Resolve-Path -LiteralPath $UrlFile).ProviderPath
$defaultUrls = $urlsPath -eq (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot 'urls.txt')).ProviderPath
$urls = @(Get-Content -LiteralPath $urlsPath | ForEach-Object { $_.Trim() } | Where-Object { $_ -and -not $_.StartsWith('#') })
$schemes = if ($defaultUrls) { @('https') } else { @('https', 'http') }
foreach ($url in $urls) {
    $parsed = $null
    if (-not [Uri]::TryCreate($url, [UriKind]::Absolute, [ref]$parsed) -or $schemes -notcontains $parsed.Scheme -or -not $parsed.Host) {
        throw "Invalid $($schemes -join '/') URL in URL file: $url"
    }
}
if ($defaultUrls) {
    if ($urls.Count -ne 150 -or @($urls | Select-Object -Unique).Count -ne 150) {
        throw 'urls.txt must contain exactly 150 distinct URLs.'
    }
    if (@($urls | Group-Object { ([Uri]$_).Host } | Where-Object Count -gt 15).Count) {
        throw 'urls.txt must have at most 15 URLs per host.'
    }
}
if (-not $urls.Count) { throw 'URL file contains no URLs.' }
$tabCounts = @($Tabs | ForEach-Object { if ($_ -eq 'All') { $urls.Count } else { [int]$_ } } | Select-Object -Unique)
foreach ($count in $tabCounts) {
    if ($count -gt $urls.Count) { throw "-Tabs $count exceeds the $($urls.Count) URLs in the URL file; use -Tabs All." }
}
$urlSource = if ($defaultUrls) { 'bench/urls.txt' } else { "private URL file ($($urls.Count) URLs, $(@($urls | ForEach-Object { ([Uri]$_).Host } | Select-Object -Unique).Count) hosts)" }

if (-not ('InertialBench.Native' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
namespace InertialBench {
    public static class Native {
        delegate bool EnumCallback(IntPtr window, IntPtr parameter);
        [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct ProcessEntry {
            public uint Size, Usage, Pid;
            public UIntPtr Heap;
            public uint Module, Threads, Parent;
            public int Priority;
            public uint Flags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Exe;
        }
        [StructLayout(LayoutKind.Sequential)] public struct Memory {
            public uint Length, Load;
            public ulong Total, Available, PageTotal, PageAvailable, VirtualTotal, VirtualAvailable, Extended;
        }
        [StructLayout(LayoutKind.Sequential)] public struct Power {
            public byte AC, Flags, Percent, Saver;
            public uint Life, FullLife;
        }
        [DllImport("user32.dll")] static extern bool EnumWindows(EnumCallback callback, IntPtr parameter);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint command);
        [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint pid);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snapshot, ref ProcessEntry entry);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool Process32NextW(IntPtr snapshot, ref ProcessEntry entry);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll")] static extern bool GlobalMemoryStatusEx(ref Memory memory);
        [DllImport("kernel32.dll")] static extern bool GetSystemPowerStatus(out Power power);
        public static bool HasWindow(uint root) {
            var tree = new HashSet<uint> { root };
            var parents = new Dictionary<uint, uint>();
            IntPtr snapshot = CreateToolhelp32Snapshot(2, 0);
            if (snapshot != new IntPtr(-1)) {
                try {
                    var entry = new ProcessEntry { Size = (uint)Marshal.SizeOf(typeof(ProcessEntry)) };
                    if (Process32FirstW(snapshot, ref entry)) do { parents[entry.Pid] = entry.Parent; } while (Process32NextW(snapshot, ref entry));
                } finally { CloseHandle(snapshot); }
            }
            bool added;
            do {
                added = false;
                foreach (var pair in parents) if (tree.Contains(pair.Value) && tree.Add(pair.Key)) added = true;
            } while (added);
            bool found = false;
            EnumWindows(delegate(IntPtr window, IntPtr parameter) {
                uint pid;
                Rect rect;
                GetWindowThreadProcessId(window, out pid);
                if (tree.Contains(pid) && IsWindowVisible(window) && GetWindow(window, 4) == IntPtr.Zero && GetWindowRect(window, out rect) && rect.Right > rect.Left && rect.Bottom > rect.Top) {
                    found = true;
                    return false;
                }
                return true;
            }, IntPtr.Zero);
            return found;
        }
        public static string Context() {
            var memory = new Memory { Length = (uint)Marshal.SizeOf(typeof(Memory)) };
            Power power;
            string load = GlobalMemoryStatusEx(ref memory) ? memory.Load + "%" : "n/a";
            if (!GetSystemPowerStatus(out power)) return "memory load=" + load + "; power=n/a";
            string ac = power.AC == 1 ? "AC" : power.AC == 0 ? "battery" : "unknown";
            string percent = power.Percent <= 100 ? power.Percent + "%" : "n/a";
            return "memory load=" + load + "; power=" + ac + "; battery=" + percent + "; saver=" + (power.Saver != 0);
        }
        public static ulong TotalMemory() {
            var memory = new Memory { Length = (uint)Marshal.SizeOf(typeof(Memory)) };
            return GlobalMemoryStatusEx(ref memory) ? memory.Total : 0;
        }
    }
}
'@
}

function Resolve-Executable([string]$Path) {
    if ($Path -and (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return (Get-Item -LiteralPath $Path).FullName
    }
    return $null
}

function Find-Browser([string]$Name, [string]$Override) {
    if ($Override) { return Resolve-Executable $Override }
    $leaf = if ($Name -eq 'Chrome') { 'chrome.exe' } else { 'msedge.exe' }
    foreach ($hive in @('HKLM:', 'HKCU:')) {
        foreach ($branch in @('SOFTWARE', 'SOFTWARE\WOW6432Node')) {
            $key = Get-Item -LiteralPath "$hive\$branch\Microsoft\Windows\CurrentVersion\App Paths\$leaf" -ErrorAction SilentlyContinue
            if ($key) {
                $candidate = Resolve-Executable ([Environment]::ExpandEnvironmentVariables([string]$key.GetValue('')).Trim('"'))
                if ($candidate -and $candidate -notmatch '(?i)EdgeWebView|WebView2') { return $candidate }
            }
        }
    }
    $relative = if ($Name -eq 'Chrome') { 'Google\Chrome\Application\chrome.exe' } else { 'Microsoft\Edge\Application\msedge.exe' }
    foreach ($base in @($env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:LOCALAPPDATA)) {
        if ($base) {
            $candidate = Resolve-Executable (Join-Path $base $relative)
            if ($candidate) { return $candidate }
        }
    }
    if ($Name -eq 'Edge' -and ${env:ProgramFiles(x86)}) {
        $edgeCore = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\EdgeCore'
        if (Test-Path -LiteralPath $edgeCore -PathType Container) {
            $candidates = @(Get-ChildItem -LiteralPath $edgeCore -Filter msedge.exe -File -Recurse -ErrorAction SilentlyContinue | Where-Object FullName -NotMatch '(?i)EdgeWebView|WebView2' | Sort-Object FullName)
            foreach ($candidate in $candidates) {
                if ($candidate.VersionInfo.ProductName -eq 'Microsoft Edge') { return $candidate.FullName }
            }
        }
    }
    return $null
}

function Assert-InertialAvailable {
    if (@(Get-CimInstance Win32_Process -Filter "Name = 'inertial-browser.exe'" -ErrorAction Stop).Count) {
        throw 'Inertial target aborted: inertial-browser.exe is already running. Close it before benchmarking; the per-user mutex and agent pipe cannot be isolated.'
    }
}

function Quote-Argument([string]$Value) {
    return '"' + [regex]::Replace([regex]::Replace($Value, '(\\*)"', '$1$1\"'), '(\\+)$', '$1$1') + '"'
}

function New-StartInfo([string]$Exe, [string[]]$Arguments, [string]$Profile, [bool]$IsInertial) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Exe
    $info.WorkingDirectory = Split-Path -Parent $Exe
    $info.UseShellExecute = $false
    $info.Arguments = ($Arguments | ForEach-Object { Quote-Argument $_ }) -join ' '
    if ($IsInertial) {
        $info.EnvironmentVariables['LOCALAPPDATA'] = $Profile
        $info.EnvironmentVariables['APPDATA'] = $Profile
        $info.EnvironmentVariables.Remove('INERTIAL_AGENT_PIPE')
        $info.EnvironmentVariables.Remove('INERTIAL_AGENT_TOKEN_FILE')
    }
    return $info
}

function Split-UrlBatches([string]$Exe, [string[]]$BaseArgs, [string[]]$Pages, [int]$MaxChars = 24000) {
    $baseLen = (Quote-Argument $Exe).Length
    foreach ($arg in $BaseArgs) { $baseLen += 1 + (Quote-Argument $arg).Length }
    $batches = New-Object 'Collections.Generic.List[string[]]'
    $current = New-Object 'Collections.Generic.List[string]'
    $len = $baseLen
    foreach ($page in $Pages) {
        $add = 1 + (Quote-Argument $page).Length
        if ($current.Count -gt 0 -and $len + $add -gt $MaxChars) {
            $batches.Add($current.ToArray())
            $current = New-Object 'Collections.Generic.List[string]'
            $len = $baseLen
        }
        $current.Add($page)
        $len += $add
    }
    if ($current.Count -gt 0) { $batches.Add($current.ToArray()) }
    return ,$batches
}

function New-Launch([string]$Name, [string]$Exe, [string[]]$Pages) {
    $profile = Join-Path ([IO.Path]::GetTempPath()) ('inertial-bench-' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($profile)
    return [pscustomobject]@{ Name = $Name; Exe = $Exe; Pages = $Pages; PendingBatches = (New-Object 'Collections.Generic.List[string[]]'); Profile = $profile; Process = $null; Started = $null; Known = @{}; Clock = $null }
}

function Start-Launch($Launch) {
    $arguments = @()
    $Launch.PendingBatches = New-Object 'Collections.Generic.List[string[]]'
    if ($Launch.Name -eq 'Inertial') {
        Assert-InertialAvailable
        if ($Launch.Pages.Count) {
            $data = Join-Path $Launch.Profile 'Inertial'
            [void][IO.Directory]::CreateDirectory($data)
            [IO.File]::WriteAllText((Join-Path $data 'settings.json'), '{"agentEnabled":true}', $utf8)
            $now = [long]([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
            $seedTabs = @(for ($i = 0; $i -lt $Launch.Pages.Count; $i++) {
                [ordered]@{ id = "bench-$i"; workspace = 'bench'; pinned = $false; url = $Launch.Pages[$i]; title = "Tab $($i + 1)"; favicon = ''; sleep = 'discarded'; lastActive = $now }
            })
            $state = [ordered]@{
                activeWorkspace = 'bench'
                workspaces = @(@{ id = 'bench'; name = 'Benchmark'; icon = 'B'; theme = @{ accent = '#8ca7ff'; gradient = @('#20263b', '#161b2c'); grain = 0.04; mode = 'dark' } })
                essentials = @(); folders = @(); tabs = $seedTabs; activeTab = 'bench-0'
                split = $null; glance = $null; compact = $false; agentEnabled = $true; settings = @{ agentEnabled = $true }
            }
            [IO.File]::WriteAllText((Join-Path $data 'session.json'), ($state | ConvertTo-Json -Depth 12 -Compress), $utf8)
        }
    } else {
        $baseArgs = @("--user-data-dir=$($Launch.Profile)", '--no-first-run', '--no-default-browser-check')
        $batches = Split-UrlBatches $Launch.Exe $baseArgs $Launch.Pages
        if ($batches.Count -gt 0) {
            $arguments = $baseArgs + $batches[0]
            for ($b = 1; $b -lt $batches.Count; $b++) { $Launch.PendingBatches.Add($batches[$b]) }
        } else {
            $arguments = $baseArgs
        }
    }
    $info = New-StartInfo $Launch.Exe $arguments $Launch.Profile ($Launch.Name -eq 'Inertial')
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $info
    $Launch.Process = $process
    $Launch.Started = [DateTime]::UtcNow
    $Launch.Clock = [Diagnostics.Stopwatch]::StartNew()
    if (-not $process.Start()) { throw 'Process.Start failed.' }
    $Launch.Known[$process.Id] = $process.StartTime.ToUniversalTime().Ticks
}

function Open-RemainingPages($Launch) {
    $baseArgs = @("--user-data-dir=$($Launch.Profile)", '--no-first-run', '--no-default-browser-check')
    foreach ($batch in $Launch.PendingBatches) {
        if ($Launch.Process.HasExited) { throw 'Launched browser exited before all URL batches opened.' }
        $info = New-StartInfo $Launch.Exe ($baseArgs + $batch) $Launch.Profile $false
        $process = New-Object Diagnostics.Process
        $process.StartInfo = $info
        $started = $false
        try {
            $started = $process.Start()
            if (-not $started) { throw 'Batch URL launch failed.' }
            if (-not $process.WaitForExit(30000)) { throw 'Batch URL forwarder timed out after 30 seconds.' }
        } finally {
            if ($started -and -not $process.HasExited) {
                try { $process.Kill(); [void]$process.WaitForExit(5000) } catch { }
            }
            $process.Dispose()
        }
    }
}

function Get-Tree($Launch) {
    if (-not $Launch.Process -or -not $Launch.Known.Count) { return }
    $all = @(Get-CimInstance Win32_Process -ErrorAction Stop)
    $tree = @{}
    $rootId = $Launch.Process.Id
    $root = $all | Where-Object ProcessId -eq $rootId | Select-Object -First 1
    if ($root -and [Math]::Abs($root.CreationDate.ToUniversalTime().Ticks - $Launch.Known[$rootId]) -gt [TimeSpan]::TicksPerMillisecond) {
        $root = $null
    } else {
        $tree[$rootId] = $Launch.Known[$rootId]
    }
    foreach ($entry in $all) {
        $id = [int]$entry.ProcessId
        if ($Launch.Known.ContainsKey($id) -and [Math]::Abs($entry.CreationDate.ToUniversalTime().Ticks - $Launch.Known[$id]) -le [TimeSpan]::TicksPerMillisecond) {
            $tree[$id] = $Launch.Known[$id]
        }
    }
    do {
        $added = $false
        foreach ($entry in $all) {
            $id = [int]$entry.ProcessId
            $parentId = [int]$entry.ParentProcessId
            if (-not $tree.ContainsKey($id) -and $tree.ContainsKey($parentId) -and $entry.CreationDate.ToUniversalTime().Ticks -ge $tree[$parentId]) {
                $tree[$id] = $entry.CreationDate.ToUniversalTime().Ticks
                $added = $true
            }
        }
    } while ($added)
    foreach ($entry in $all) {
        $id = [int]$entry.ProcessId
        if ($tree.ContainsKey($id)) {
            $process = $null
            try {
                $process = [Diagnostics.Process]::GetProcessById($id)
                $birth = $process.StartTime.ToUniversalTime().Ticks
                $sameKnown = -not $Launch.Known.ContainsKey($id) -or $birth -eq $Launch.Known[$id]
                if ($sameKnown -and [Math]::Abs($birth - $entry.CreationDate.ToUniversalTime().Ticks) -le [TimeSpan]::TicksPerMillisecond) {
                    $Launch.Known[$id] = $birth
                    [pscustomobject]@{ Id = $id; Birth = $birth; Cpu = $process.TotalProcessorTime.TotalSeconds; Working = $process.WorkingSet64; Private = $process.PrivateMemorySize64 }
                }
            } catch { } finally { if ($process) { $process.Dispose(); $process = $null } }
        }
    }
}

function Wait-Window($Launch) {
    while ($Launch.Clock.Elapsed.TotalSeconds -lt 60) {
        if ([InertialBench.Native]::HasWindow([uint32]$Launch.Process.Id)) {
            $milliseconds = $Launch.Clock.Elapsed.TotalMilliseconds
            $Launch.Clock.Stop()
            return $milliseconds
        }
        Start-Sleep -Milliseconds 10
    }
    throw 'No visible, nonzero-size, ownerless window appeared within 60 seconds.'
}

function Stop-Launch($Launch) {
    if (-not $Launch) { return }
    try {
        if ($Launch.Process -and $Launch.Known.Count) {
            try { $null = @(Get-Tree $Launch) } catch { Write-Warning "Could not refresh cleanup tree: $($_.Exception.Message)" }
            $ids = @($Launch.Process.Id) + @($Launch.Known.Keys | Where-Object { $_ -ne $Launch.Process.Id })
            foreach ($id in $ids) {
                $process = $null
                $verified = $false
                try {
                    if (-not $Launch.Known.ContainsKey([int]$id)) { continue }
                    $process = [Diagnostics.Process]::GetProcessById([int]$id)
                    if ($process.StartTime.ToUniversalTime().Ticks -ne $Launch.Known[[int]$id]) { continue }
                    $verified = $true
                    $killInfo = New-StartInfo (Join-Path $env:SystemRoot 'System32\taskkill.exe') @('/T', '/F', '/PID', [string]$id) '' $false
                    $killInfo.CreateNoWindow = $true
                    $killInfo.RedirectStandardOutput = $true
                    $killInfo.RedirectStandardError = $true
                    $killer = [Diagnostics.Process]::Start($killInfo)
                    try {
                        $killOutput = $killer.StandardOutput.ReadToEndAsync()
                        $killErrors = $killer.StandardError.ReadToEndAsync()
                        $killer.WaitForExit()
                        $null = $killOutput.GetAwaiter().GetResult()
                        $null = $killErrors.GetAwaiter().GetResult()
                    } finally { $killer.Dispose() }
                    if (-not $process.WaitForExit(5000)) { $process.Kill(); [void]$process.WaitForExit(5000) }
                    if (-not $process.HasExited) { Write-Warning "Launched PID $id could not be terminated." }
                } catch {
                    if ($process -and $verified) {
                        try { if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() } }
                        catch { Write-Warning "Could not terminate launched PID ${id}: $($_.Exception.Message)" }
                    }
                } finally { if ($process) { $process.Dispose() } }
            }
        }
    } finally {
        if ($Launch.Process) { $Launch.Process.Dispose() }
        $profile = [IO.Path]::GetFullPath($Launch.Profile)
        $temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\') + '\'
        if (-not $profile.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) -or [IO.Path]::GetFileName($profile) -notmatch '^inertial-bench-[0-9a-f]{32}$') {
            throw 'Refusing to remove an unexpected profile path.'
        }
        for ($attempt = 0; $attempt -lt 6; $attempt++) {
            try { if (Test-Path -LiteralPath $profile) { Remove-Item -LiteralPath $profile -Recurse -Force }; break }
            catch { if ($attempt -eq 5) { Write-Warning "Temp profile could not be removed: $profile" } else { Start-Sleep -Milliseconds 300 } }
        }
    }
}

function Invoke-InertialCli($Launch, [string[]]$Arguments) {
    $info = New-StartInfo $InertialCli $Arguments $Launch.Profile $true
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $info
    $started = $false
    try {
        $started = $process.Start()
        if (-not $started) { throw 'CLI launch failed.' }
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(20000)) { throw 'Inertial CLI timed out after 20 seconds.' }
        $stdout = $output.GetAwaiter().GetResult()
        $stderr = $errors.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw "Inertial CLI failed: $stderr" }
        $parsedResult = $stdout | ConvertFrom-Json
        return $parsedResult
    } finally {
        if ($started -and -not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}

function Wake-InertialTabs($Launch) {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $tabList = $null
    do {
        try { $tabList = @(Invoke-InertialCli $Launch @('tabs', '--json')); break }
        catch { if ($deadline.Elapsed.TotalSeconds -ge 60) { throw }; Start-Sleep -Milliseconds 250 }
    } while ($true)
    if ($tabList.Count -ne $Launch.Pages.Count) { throw "Seeded $($Launch.Pages.Count) tabs but CLI returned $($tabList.Count)." }
    $failed = 0
    foreach ($tab in $tabList) {
        if ($tab.workspace -ne 'bench' -or $tab.id -notmatch '^bench-\d+$') { throw 'Session did not load into the normal benchmark workspace.' }
        try { $null = Invoke-InertialCli $Launch @('eval', '--tab', [string]$tab.id, '1', '--json') }
        catch { $failed++; Write-Warning "wake $($tab.id) failed: $($_.Exception.Message)" }
    }
    $failed
}

function Wait-Idle($Launch, [double]$Seconds) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.Elapsed.TotalSeconds -lt $Seconds) {
        if ($Launch.Process.HasExited) { throw 'Launched browser exited before measurement completed.' }
        Start-Sleep -Milliseconds ([int][Math]::Min(1000, [Math]::Max(1, ($Seconds - $watch.Elapsed.TotalSeconds) * 1000)))
    }
}

function Measure-Launch($Launch) {
    $before = @{}
    foreach ($entry in @(Get-Tree $Launch)) { $before[$entry.Id] = $entry }
    if (-not $before.Count) { throw 'Browser process tree is empty.' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Wait-Idle $Launch $IdleSeconds
    $after = @(Get-Tree $Launch)
    $clock.Stop()
    if (-not $after.Count) { throw 'Browser process tree disappeared.' }
    $cpuSeconds = 0.0
    $working = 0L
    $private = 0L
    $matched = 0
    foreach ($entry in $after) {
        $working += $entry.Working
        $private += $entry.Private
        if ($before.ContainsKey($entry.Id) -and $before[$entry.Id].Birth -eq $entry.Birth) {
            $cpuSeconds += [Math]::Max(0, $entry.Cpu - $before[$entry.Id].Cpu)
            $matched++
        }
    }
    $dedicated = $null
    $shared = $null
    try {
        $counter = Get-Counter -Counter @('\GPU Process Memory(*)\Dedicated Usage', '\GPU Process Memory(*)\Shared Usage') -ErrorAction Stop
        $dedicated = 0.0
        $shared = 0.0
        $treeIds = @{}
        foreach ($entry in $after) { $treeIds[$entry.Id] = $true }
        foreach ($sample in $counter.CounterSamples) {
            if ($sample.InstanceName -match 'pid_(\d+)_') {
                $id = [int]$Matches[1]
                if ($treeIds.ContainsKey($id)) {
                    if ($sample.Status -ne 0 -and $sample.Status -ne 1) { throw 'GPU counter sample unavailable.' }
                    if ($sample.Path -match '\\Dedicated Usage$') { $dedicated += $sample.CookedValue }
                    elseif ($sample.Path -match '\\Shared Usage$') { $shared += $sample.CookedValue }
                }
            }
        }
    } catch { $dedicated = $null; $shared = $null }
    return [pscustomobject]@{
        Processes = $after.Count; Working = $working / 1MB; Private = $private / 1MB
        Cpu = if ($matched) { $cpuSeconds / ($clock.Elapsed.TotalSeconds * $logicalCores) * 100 } else { $null }
        Dedicated = if ($null -ne $dedicated) { $dedicated / 1MB } else { $null }
        Shared = if ($null -ne $shared) { $shared / 1MB } else { $null }
        Notes = "CPU seconds=$($cpuSeconds.ToString('F3', $invariant)); CPU matched PIDs=$matched; idle elapsed=$($clock.Elapsed.TotalSeconds.ToString('F2', $invariant))s; $([InertialBench.Native]::Context())"
    }
}

function Number($Value) {
    if ($null -eq $Value) { return 'n/a' }
    return ([double]$Value).ToString('F2', $invariant)
}

function Cell($Value) { return ([string]$Value).Replace('|', '\|').Replace("`r", ' ').Replace("`n", ' ') }

function Add-Row([string]$Browser, [string]$Case, $Cold, $Metrics, [string]$Notes) {
    $values = @($Browser, $Case, (Number $Cold), 'n/a', 'n/a', 'n/a', 'n/a', 'n/a', 'n/a', $Notes)
    if ($Metrics) {
        $values[3] = [string]$Metrics.Processes
        $values[4] = Number $Metrics.Working
        $values[5] = Number $Metrics.Private
        $values[6] = Number $Metrics.Cpu
        $values[7] = Number $Metrics.Dedicated
        $values[8] = Number $Metrics.Shared
        $values[9] = ($Metrics.Notes + '; ' + $Notes).TrimEnd(';', ' ')
    }
    $line = '| ' + (($values | ForEach-Object { Cell $_ }) -join ' | ') + ' |'
    [IO.File]::AppendAllText($resultPath, $line + [Environment]::NewLine, $utf8)
    Write-Host $line
}

try {
    $machineCpu = @(Get-CimInstance Win32_Processor)
    $machineSystem = Get-CimInstance Win32_ComputerSystem
    $machineOs = Get-CimInstance Win32_OperatingSystem
    $cpuName = ($machineCpu.Name | Select-Object -Unique) -join ', '
    $logicalCores = [int]$machineSystem.NumberOfLogicalProcessors
    $ramBytes = [double]$machineSystem.TotalPhysicalMemory
    $osName = $machineOs.Caption
    $osBuild = $machineOs.BuildNumber
} catch {
    $cpuName = (Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').ProcessorNameString
    $logicalCores = [Environment]::ProcessorCount
    $ramBytes = [double][InertialBench.Native]::TotalMemory()
    $osName = 'Windows'
    $osBuild = (Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber
}
if ($logicalCores -lt 1) { throw 'Could not determine logical processor count.' }
$executables = @{
    Inertial = Resolve-Executable $InertialExe
    Chrome = Find-Browser 'Chrome' $ChromeExe
    Edge = Find-Browser 'Edge' $EdgeExe
}
if (-not $InertialCli -and $executables.Inertial) {
    $dir = Split-Path -Parent $executables.Inertial
    $InertialCli = @((Join-Path $dir 'bin\inertial.exe'), (Join-Path $dir 'inertial.exe')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
$InertialCli = Resolve-Executable $InertialCli
$date = Get-Date
$resultsDir = Join-Path $PSScriptRoot 'results'
[void][IO.Directory]::CreateDirectory($resultsDir)
$resultPath = Join-Path $resultsDir ($date.ToString('yyyy-MM-dd') + '.md')
$settleDescription = if ($customSettle) { Number $SettleSeconds } else { '30 + N/2' }
$versions = foreach ($name in $Targets) {
    $exe = $executables[$name]
    if ($exe) { "$name $([Diagnostics.FileVersionInfo]::GetVersionInfo($exe).FileVersion) ($exe)" } else { "$name unavailable" }
}
$header = @(
    '', "## Benchmark $($date.ToString('yyyy-MM-dd HH:mm:ss zzz'))", '',
    "Machine: $env:COMPUTERNAME; CPU: $cpuName; logical cores: $logicalCores; RAM: $(($ramBytes / 1GB).ToString('F2', $invariant)) GiB; OS: $osName, build $osBuild.", '',
    "Versions: $($versions -join '; '). CLI: $InertialCli.", '',
    "Parameters: Targets=$($Targets -join ','); Tabs=$($tabCounts -join ','); StartRuns=$StartRuns; SettleSeconds=$settleDescription; IdleSeconds=$IdleSeconds; SleepSettleSeconds=$SleepSettleSeconds; DryRun=$DryRun; PowerShell=$($PSVersionTable.PSVersion).", '',
    "URLs: $urlSource, SHA256 $((Get-FileHash -LiteralPath $urlsPath -Algorithm SHA256).Hash). Initial context: $([InertialBench.Native]::Context()).", '',
    'Fresh-profile cold start measures the first visible, nonzero-size, ownerless window; it does not verify painted content or flush OS disk caches. No URLs are passed for cold start; Inertial uses its default one-tab session. Window polling uses a native descendant snapshot about every 10 ms. Steady-state trees are recursively re-enumerated through Win32_Process.ParentProcessId at both measurement endpoints. Memory is sampled at the end; summed working set double-counts shared pages. CPU is normalized to all logical cores and includes only PIDs with the same creation time at both endpoints. GPU uses one PDH Get-Counter call per measurement; unavailable counters are n/a. MB means MiB. Site availability and browser background throttling can affect results. Inertial sleep policy may do little on AC at low memory pressure.', '',
    '| Browser | Case | Cold start ms | Processes | Working set MB | Private MB | CPU % avg | GPU dedicated MB | GPU shared MB | Notes |',
    '| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |'
)
[IO.File]::AppendAllText($resultPath, ($header -join [Environment]::NewLine) + [Environment]::NewLine, $utf8)
Write-Host $header[-2]
Write-Host $header[-1]
foreach ($name in $Targets) {
    $exe = $executables[$name]
    if (-not $exe) {
        $reason = if ($name -eq 'Inertial') { 'not provided: supply an existing -InertialExe' } else { 'not installed (or executable override not found)' }
        Add-Row $name 'unavailable' $null $null $reason
        continue
    }
    if ($name -eq 'Inertial') {
        try { Assert-InertialAvailable }
        catch { Add-Row $name 'aborted' $null $null $_.Exception.Message; continue }
    }
    if ($DryRun) {
        Add-Row $name 'cold start' $null $null "dry run: $StartRuns launches planned; no browser launched"
        foreach ($count in $tabCounts) {
            $settle = if ($customSettle) { $SettleSeconds } else { 30 + $count / 2.0 }
            Add-Row $name "$count tabs" $null $null "dry run: settle=$($settle)s; idle=$($IdleSeconds)s; no browser launched"
            if ($name -eq 'Inertial') { Add-Row $name "$count tabs + sleep settle" $null $null "dry run: extra settle=$($SleepSettleSeconds)s then idle=$($IdleSeconds)s; CLI available=$([bool]$InertialCli)" }
        }
        continue
    }
    $timings = @()
    $coldErrors = @()
    for ($run = 1; $run -le $StartRuns; $run++) {
        $launch = $null
        try {
            Write-Host "$name cold start $run/$StartRuns" -ForegroundColor Cyan
            $launch = New-Launch $name $exe @()
            Start-Launch $launch
            $timings += Wait-Window $launch
        } catch { $coldErrors += "run ${run}: $($_.Exception.Message)" }
        finally { Stop-Launch $launch }
    }
    $median = $null
    if ($timings.Count -eq $StartRuns) {
        $sorted = @($timings | Sort-Object)
        $middle = [int][Math]::Floor($sorted.Count / 2)
        $median = if ($sorted.Count % 2) { $sorted[$middle] } else { ($sorted[$middle - 1] + $sorted[$middle]) / 2.0 }
    }
    $coldNote = "successful runs=$($timings.Count)/$StartRuns; ms=[$(($timings | ForEach-Object { Number $_ }) -join ', ')]"
    if ($coldErrors.Count) { $coldNote += '; median unavailable because a launch failed; ' + ($coldErrors -join '; ') }
    Add-Row $name 'cold start' $median $null $coldNote
    if ($name -eq 'Inertial' -and -not $InertialCli) {
        Add-Row $name 'steady state unavailable' $null $null 'CLI not found: supply -InertialCli or the sibling inertial.exe; cold start completed independently.'
        continue
    }
    foreach ($count in $tabCounts) {
        $launch = $null
        $case = "$count tabs"
        try {
            $settle = if ($customSettle) { $SettleSeconds } else { 30 + $count / 2.0 }
            Write-Host "$name $case; settle=$($settle)s; idle=$($IdleSeconds)s" -ForegroundColor Cyan
            $launch = New-Launch $name $exe @($urls | Select-Object -First $count)
            Start-Launch $launch
            $null = Wait-Window $launch
            $wakeNote = ''
            if ($name -eq 'Inertial') { $wakeNote = "; wake failures=$(Wake-InertialTabs $launch)" }
            elseif ($launch.PendingBatches.Count) { Open-RemainingPages $launch }
            Wait-Idle $launch $settle
            $metrics = Measure-Launch $launch
            Add-Row $name $case $null $metrics "settle=$($settle)s$wakeNote"
            if ($name -eq 'Inertial') {
                $case = "$count tabs + sleep settle"
                Write-Host "$name $case; extra settle=$($SleepSettleSeconds)s; idle=$($IdleSeconds)s" -ForegroundColor Cyan
                Wait-Idle $launch $SleepSettleSeconds
                $metrics = Measure-Launch $launch
                $sleepNote = ''
                try {
                    $tabList = @(Invoke-InertialCli $launch @('tabs', '--json'))
                    $counts = foreach ($state in @('live', 'throttled', 'frozen', 'discarded')) { "$state=$(@($tabList | Where-Object sleep -eq $state).Count)" }
                    $sleepNote = $counts -join ', '
                    if ($tabList.Count -ne $count) { $sleepNote += "; WARNING: expected $count tabs, found $($tabList.Count)" }
                } catch { $sleepNote = "sleep counts=n/a: $($_.Exception.Message)" }
                Add-Row $name $case $null $metrics "extra settle=$($SleepSettleSeconds)s; $sleepNote"
            }
        } catch { Add-Row $name $case $null $null "failed: $($_.Exception.Message)" }
        finally { Stop-Launch $launch }
    }
}
Write-Host "Results appended to $resultPath"
