param(
    [string]$Exe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist\Inertial\inertial.exe'),
    [string]$ProfileDir = (Join-Path $env:TEMP ('inertial-window-' + [guid]::NewGuid().ToString('N').Substring(0, 8))),
    [switch]$Keep
)

$ErrorActionPreference = 'Stop'
Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
[DllImport("user32.dll")] public static extern uint GetDoubleClickTime();
public struct RECT { public int Left, Top, Right, Bottom; }
'@

$results = New-Object System.Collections.Generic.List[object]
function Check([string]$Step, [scriptblock]$Body) {
    try { $d = & $Body; $results.Add([pscustomobject]@{ Step = $Step; Result = 'PASS'; Detail = "$d" }) }
    catch { $results.Add([pscustomobject]@{ Step = $Step; Result = 'FAIL'; Detail = $_.Exception.Message }) }
}
function Wait-For([scriptblock]$Cond, [string]$Msg) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Cond)) { if ($sw.ElapsedMilliseconds -gt 5000) { throw $Msg }; Start-Sleep -Milliseconds 50 }
}
function SysCommand([int]$Code) { $null = [W.U]::SendMessage($script:hwnd, 0x0112, [IntPtr]$Code, [IntPtr]::Zero) }

$oldHome = $env:INERTIAL_HOME
$p = $null
try {
    New-Item -ItemType Directory -Force $ProfileDir | Out-Null
    $env:INERTIAL_HOME = $ProfileDir
    $p = Start-Process -FilePath $Exe -PassThru
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $p.Refresh()
        if ($p.MainWindowHandle -ne [IntPtr]::Zero) { break }
        if ($p.HasExited -or $sw.Elapsed.TotalSeconds -gt 30) { throw 'no main window within 30 s' }
        Start-Sleep -Milliseconds 100
    }
    $script:hwnd = $p.MainWindowHandle
    Start-Sleep -Seconds 2

    Check 'caption has minimize, maximize, resize' {
        $style = [W.U]::GetWindowLong($script:hwnd, -16)
        foreach ($bit in @(@('WS_MINIMIZEBOX', 0x20000), @('WS_MAXIMIZEBOX', 0x10000), @('WS_THICKFRAME', 0x40000))) {
            if (-not ($style -band $bit[1])) { throw "style 0x$('{0:X8}' -f $style) lacks $($bit[0])" }
        }
        'style 0x{0:X8}' -f $style
    }
    Check 'maximize' { SysCommand 0xF030; Wait-For { [W.U]::IsZoomed($script:hwnd) } 'not maximized'; 'zoomed' }
    Check 'restore' { SysCommand 0xF120; Wait-For { -not [W.U]::IsZoomed($script:hwnd) } 'still maximized'; 'restored' }
    Check 'double-click caption maximizes' {
        $null = [W.U]::SetWindowPos($script:hwnd, [IntPtr]::Zero, 40, 40, 900, 600, 0x0004)
        $null = [W.U]::SetForegroundWindow($script:hwnd)
        $r = New-Object W.U+RECT
        $null = [W.U]::GetWindowRect($script:hwnd, [ref]$r)
        $x = [int](($r.Left + $r.Right) / 2); $y = $r.Top + 12
        $hit = [W.U]::SendMessage($script:hwnd, 0x0084, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)))
        $null = [W.U]::SetCursorPos($x, $y)
        Start-Sleep -Milliseconds 200
        foreach ($i in 1, 2) { [W.U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [W.U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60 }
        Wait-For { [W.U]::IsZoomed($script:hwnd) } "not maximized (hit-test at $x,$y = $hit)"
        SysCommand 0xF120
        "hit-test $hit, zoomed"
    }
    Check 'minimize' { SysCommand 0xF020; Wait-For { [W.U]::IsIconic($script:hwnd) } 'not minimized'; SysCommand 0xF120; 'iconic' }
    Check 'close' { $null = $p.CloseMainWindow(); if (-not $p.WaitForExit(15000)) { throw 'still running 15 s after close' }; "exit $($p.ExitCode)" }
}
catch { $results.Add([pscustomobject]@{ Step = 'harness'; Result = 'FAIL'; Detail = $_.Exception.Message }) }
finally {
    if ($p -and -not $p.HasExited) { cmd /c "taskkill /T /F /PID $($p.Id) >nul 2>&1" }
    $env:INERTIAL_HOME = $oldHome
    if (-not $Keep -and (Test-Path -LiteralPath $ProfileDir)) {
        Start-Sleep -Milliseconds 300
        Remove-Item -LiteralPath $ProfileDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$failed = @($results | Where-Object { $_.Result -eq 'FAIL' }).Count
$results | Format-Table -AutoSize -Wrap | Out-String -Width 220 | Write-Host
Write-Host $(if ($failed) { "FAIL ($failed)" } else { 'PASS' })
exit $(if ($failed) { 1 } else { 0 })
