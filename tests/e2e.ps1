param(
    [string]$Exe = 'C:\Users\azmel\inertial\dist\Inertial\inertial.exe',
    [string]$Cli,
    [int]$ReadyTimeoutSec = 30
)

$ErrorActionPreference = 'Stop'

if (-not $Cli) {
    $candidate = Join-Path (Split-Path -Parent $Exe) 'bin\inertial.exe'
    if (Test-Path -LiteralPath $candidate) {
        $Cli = $candidate
    } else {
        $Cli = 'C:\Users\azmel\inertial\dist\Inertial\bin\inertial.exe'
    }
}

$win32Source = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class InertialInput
{
    public const int INPUT_MOUSE = 0;
    public const int INPUT_KEYBOARD = 1;
    public const uint KEYEVENTF_KEYUP = 0x0002;
    public const uint KEYEVENTF_UNICODE = 0x0004;
    public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
    public const uint MOUSEEVENTF_LEFTUP = 0x0004;
    public const int SW_SHOWNORMAL = 1;
    public const int SW_SHOWMINIMIZED = 2;
    public const int SW_SHOWMAXIMIZED = 3;
    public const int SW_SHOW = 5;
    public const int SW_RESTORE = 9;
    public const uint WM_KEYDOWN = 0x0100;
    public const uint WM_KEYUP = 0x0101;
    public const uint WM_CHAR = 0x0102;
    public const uint WM_SYSCOMMAND = 0x0112;
    public const int SC_MINIMIZE = 0xF020;
    public const int SC_MAXIMIZE = 0xF030;
    public const int SC_RESTORE = 0xF120;

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct WINDOWPLACEMENT
    {
        public int length;
        public int flags;
        public int showCmd;
        public POINT ptMinPosition;
        public POINT ptMaxPosition;
        public RECT rcNormalPosition;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT
    {
        public int dx;
        public int dy;
        public uint mouseData;
        public uint dwFlags;
        public uint time;
        public IntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct KEYBDINPUT
    {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint time;
        public IntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct HARDWAREINPUT
    {
        public uint uMsg;
        public ushort wParamL;
        public ushort wParamH;
    }

    [StructLayout(LayoutKind.Explicit)]
    public struct INPUTUNION
    {
        [FieldOffset(0)] public MOUSEINPUT mi;
        [FieldOffset(0)] public KEYBDINPUT ki;
        [FieldOffset(0)] public HARDWAREINPUT hi;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT
    {
        public uint type;
        public INPUTUNION u;
    }

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool EnumChildWindows(IntPtr hWndParent, EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern IntPtr GetWindow(IntPtr hWnd, uint uCmd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool BringWindowToTop(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [DllImport("user32.dll")]
    public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);

    [DllImport("kernel32.dll")]
    public static extern uint GetCurrentThreadId();

    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

    [DllImport("user32.dll")]
    public static extern uint MapVirtualKeyW(uint uCode, uint uMapType);

    [DllImport("user32.dll")]
    public static extern bool SetCursorPos(int X, int Y);

    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern bool GetWindowPlacement(IntPtr hWnd, ref WINDOWPLACEMENT lpwndpl);

    [DllImport("user32.dll")]
    public static extern bool PostMessageW(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool SetProcessDPIAware();

    public static void InitDpi()
    {
        try { SetProcessDPIAware(); } catch { }
    }

    public static bool CanSendInput(out int lastError)
    {
        var arr = new INPUT[1];
        arr[0].type = INPUT_KEYBOARD;
        arr[0].u.ki = new KEYBDINPUT { wVk = 0x10, dwFlags = KEYEVENTF_KEYUP };
        uint r = SendInput(1, arr, Marshal.SizeOf(typeof(INPUT)));
        lastError = Marshal.GetLastWin32Error();
        return r > 0;
    }

    public static IntPtr FindMainWindow(int pid)
    {
        IntPtr found = IntPtr.Zero;
        IntPtr fallback = IntPtr.Zero;
        EnumWindows((hWnd, lParam) =>
        {
            uint procId;
            GetWindowThreadProcessId(hWnd, out procId);
            if ((int)procId != pid) return true;
            if (!IsWindowVisible(hWnd)) return true;
            if (GetWindow(hWnd, 4) != IntPtr.Zero) return true;
            var sb = new StringBuilder(256);
            GetWindowTextW(hWnd, sb, sb.Capacity);
            string title = sb.ToString();
            if (title == "Inertial")
            {
                found = hWnd;
                return false;
            }
            if (fallback == IntPtr.Zero)
            {
                RECT r;
                if (GetWindowRect(hWnd, out r) && (r.Right - r.Left) > 200 && (r.Bottom - r.Top) > 200)
                {
                    fallback = hWnd;
                }
            }
            return true;
        }, IntPtr.Zero);
        return found != IntPtr.Zero ? found : fallback;
    }

    public static RECT FindContentChildRect(IntPtr mainHwnd)
    {
        RECT mainRect;
        GetWindowRect(mainHwnd, out mainRect);
        RECT best = mainRect;
        long bestArea = 0;
        EnumChildWindows(mainHwnd, (child, lParam) =>
        {
            if (!IsWindowVisible(child)) return true;
            RECT r;
            if (!GetWindowRect(child, out r)) return true;
            int w = r.Right - r.Left;
            int h = r.Bottom - r.Top;
            if (w < 100 || h < 100) return true;
            int mw = mainRect.Right - mainRect.Left;
            if (r.Left > mainRect.Left + 50 && w < mw - 50)
            {
                long area = (long)w * h;
                if (area > bestArea)
                {
                    bestArea = area;
                    best = r;
                }
            }
            return true;
        }, IntPtr.Zero);
        return best;
    }

    public static bool FocusWindow(IntPtr hWnd)
    {
        if (hWnd == IntPtr.Zero) return false;
        if (IsIconic(hWnd))
        {
            ShowWindow(hWnd, SW_RESTORE);
            Thread.Sleep(100);
        }
        IntPtr fg = GetForegroundWindow();
        uint curTid = GetCurrentThreadId();
        uint fgPid;
        uint fgTid = fg != IntPtr.Zero ? GetWindowThreadProcessId(fg, out fgPid) : 0;
        uint targetPid;
        uint targetTid = GetWindowThreadProcessId(hWnd, out targetPid);
        bool attachedFg = false;
        bool attachedTarget = false;
        try
        {
            if (fgTid != 0 && fgTid != curTid)
            {
                attachedFg = AttachThreadInput(curTid, fgTid, true);
            }
            if (targetTid != 0 && targetTid != curTid)
            {
                attachedTarget = AttachThreadInput(curTid, targetTid, true);
            }
            ShowWindow(hWnd, SW_SHOW);
            BringWindowToTop(hWnd);
            SetForegroundWindow(hWnd);
        }
        finally
        {
            if (attachedTarget) AttachThreadInput(curTid, targetTid, false);
            if (attachedFg) AttachThreadInput(curTid, fgTid, false);
        }
        Thread.Sleep(80);
        return GetForegroundWindow() == hWnd;
    }

    private static INPUT MakeKey(ushort vk, bool up)
    {
        uint flags = up ? KEYEVENTF_KEYUP : 0;
        ushort scan = (ushort)MapVirtualKeyW(vk, 0);
        var input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.u.ki = new KEYBDINPUT
        {
            wVk = vk,
            wScan = scan,
            dwFlags = flags,
            time = 0,
            dwExtraInfo = IntPtr.Zero
        };
        return input;
    }

    public static uint SendKeyCombo(ushort[] modifiers, ushort vk)
    {
        var list = new List<INPUT>();
        if (modifiers != null)
        {
            foreach (ushort m in modifiers)
            {
                list.Add(MakeKey(m, false));
            }
        }
        list.Add(MakeKey(vk, false));
        list.Add(MakeKey(vk, true));
        if (modifiers != null)
        {
            for (int i = modifiers.Length - 1; i >= 0; i--)
            {
                list.Add(MakeKey(modifiers[i], true));
            }
        }
        INPUT[] arr = list.ToArray();
        return SendInput((uint)arr.Length, arr, Marshal.SizeOf(typeof(INPUT)));
    }

    public static void SendUnicodeText(string text)
    {
        if (string.IsNullOrEmpty(text)) return;
        foreach (char c in text)
        {
            INPUT[] pair = new INPUT[2];
            pair[0].type = INPUT_KEYBOARD;
            pair[0].u.ki = new KEYBDINPUT
            {
                wVk = 0,
                wScan = (ushort)c,
                dwFlags = KEYEVENTF_UNICODE,
                time = 0,
                dwExtraInfo = IntPtr.Zero
            };
            pair[1].type = INPUT_KEYBOARD;
            pair[1].u.ki = new KEYBDINPUT
            {
                wVk = 0,
                wScan = (ushort)c,
                dwFlags = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                time = 0,
                dwExtraInfo = IntPtr.Zero
            };
            SendInput(2, pair, Marshal.SizeOf(typeof(INPUT)));
            Thread.Sleep(5);
        }
    }

    public static void PostTextAndEnter(IntPtr hWnd, string text)
    {
        if (!string.IsNullOrEmpty(text))
        {
            foreach (char c in text)
            {
                PostMessageW(hWnd, WM_CHAR, (IntPtr)c, IntPtr.Zero);
                Thread.Sleep(5);
            }
        }
        Thread.Sleep(100);
        PostMessageW(hWnd, WM_KEYDOWN, (IntPtr)0x0D, IntPtr.Zero);
        PostMessageW(hWnd, WM_KEYUP, (IntPtr)0x0D, IntPtr.Zero);
    }

    public static void PostKey(IntPtr hWnd, ushort vk)
    {
        PostMessageW(hWnd, WM_KEYDOWN, (IntPtr)vk, IntPtr.Zero);
        Thread.Sleep(20);
        PostMessageW(hWnd, WM_KEYUP, (IntPtr)vk, IntPtr.Zero);
    }

    public static void ClickAt(int x, int y, bool altHeld)
    {
        SetCursorPos(x, y);
        Thread.Sleep(40);
        if (altHeld)
        {
            INPUT[] altDown = new INPUT[] { MakeKey(0xA4, false) };
            SendInput(1, altDown, Marshal.SizeOf(typeof(INPUT)));
            Thread.Sleep(40);
        }
        INPUT[] click = new INPUT[2];
        click[0].type = INPUT_MOUSE;
        click[0].u.mi = new MOUSEINPUT { dwFlags = MOUSEEVENTF_LEFTDOWN };
        click[1].type = INPUT_MOUSE;
        click[1].u.mi = new MOUSEINPUT { dwFlags = MOUSEEVENTF_LEFTUP };
        SendInput(2, click, Marshal.SizeOf(typeof(INPUT)));
        Thread.Sleep(40);
        if (altHeld)
        {
            INPUT[] altUp = new INPUT[] { MakeKey(0xA4, true) };
            SendInput(1, altUp, Marshal.SizeOf(typeof(INPUT)));
            Thread.Sleep(40);
        }
    }

    public static int GetShowCmd(IntPtr hWnd)
    {
        var wp = new WINDOWPLACEMENT();
        wp.length = Marshal.SizeOf(typeof(WINDOWPLACEMENT));
        if (!GetWindowPlacement(hWnd, ref wp)) return -1;
        return wp.showCmd;
    }

    public static void SendSysCommand(IntPtr hWnd, int cmd)
    {
        PostMessageW(hWnd, WM_SYSCOMMAND, (IntPtr)cmd, IntPtr.Zero);
    }
}
'@

if (-not ('InertialInput' -as [type])) {
    Add-Type -TypeDefinition $win32Source -Language CSharp
}
[InertialInput]::InitDpi()
$sendInputErr = 0
$script:useSendInput = [InertialInput]::CanSendInput([ref]$sendInputErr)
$script:inputModeDesc = if ($script:useSendInput) { 'SendInput' } else { "CDP/PostMessage fallback (SendInput denied err=$sendInputErr on non-input desktop)" }

$results = New-Object System.Collections.Generic.List[object]
$launchedPids = New-Object System.Collections.Generic.List[int]
$launchedProcs = New-Object System.Collections.Generic.List[object]
$script:fatal = $null
$script:proc = $null
$script:hwnd = [IntPtr]::Zero
$script:readyMs = 0

function Add-Result([string]$Step, [string]$Result, [string]$Detail) {
    $results.Add([pscustomobject]@{ Step = $Step; Result = $Result; Detail = $Detail })
}

function Invoke-Step([string]$Name, [scriptblock]$Body, [switch]$Fatal) {
    if ($script:fatal) {
        Add-Result $Name 'FAIL' "not run: '$($script:fatal)' failed"
        return
    }
    try {
        $detail = & $Body
        if ($detail -is [hashtable] -and $detail.ContainsKey('Skip') -and $detail.Skip) {
            Add-Result $Name 'SKIP' ([string]$detail.Detail)
        } else {
            Add-Result $Name 'PASS' (($detail | Out-String).Trim())
        }
    } catch {
        Add-Result $Name 'FAIL' $_.Exception.Message
        if ($Fatal) { $script:fatal = $Name }
    }
}

function Assert([bool]$Cond, [string]$Msg) {
    if (-not $Cond) { throw $Msg }
}

function Wait-Until([scriptblock]$Cond, [string]$Msg, [int]$Ms = 5000, [int]$PollMs = 60) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Cond)) {
        if ($sw.ElapsedMilliseconds -gt $Ms) { throw $Msg }
        Start-Sleep -Milliseconds $PollMs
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

$profileDir = Join-Path $env:TEMP ('inertial-e2e-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
$fixtureDir = Join-Path $profileDir 'fixtures'
$pipeName = 'inertial-e2e-' + [guid]::NewGuid().ToString('N')
$downloadFileName = 'inertial-e2e-' + [guid]::NewGuid().ToString('N').Substring(0, 8) + '.bin'
$downloadsDir = Join-Path $env:USERPROFILE 'Downloads'

function Invoke-Pipe([string]$Cmd, [hashtable]$Body = @{}) {
    $token = (Get-Content -Raw (Join-Path $profileDir 'agent.token')).Trim()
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
    Invoke-Pipe 'bridge' @{ command = (@{ cmd = $Command } + $Body) }
}

function Invoke-Cdp([string]$Method, [hashtable]$Params, [string]$TabId = '') {
    $body = @{ method = $Method; params = $Params }
    if ($TabId) { $body['tab'] = $TabId }
    Invoke-Pipe 'cdp' $body
}

function Get-UserWorkspaceIds($s) {
    @($s.workspaces | Where-Object { $_.name -ne 'Agents' } | ForEach-Object { $_.id })
}

function Get-UserTabs($s) {
    $ids = @(Get-UserWorkspaceIds $s)
    @($s.tabs | Where-Object { $ids -contains $_.workspace })
}

function Get-WorkspaceTabs($s, [string]$WsId) {
    @($s.tabs | Where-Object { $_.workspace -eq $WsId })
}

function Read-Shared([string]$Path) {
    try {
        $fs = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite,Delete')
        try { (New-Object IO.StreamReader $fs).ReadToEnd() } finally { $fs.Dispose() }
    } catch { '' }
}

function Get-TreePids([int]$RootPid) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId -ErrorAction SilentlyContinue)
    $byParent = @{}
    foreach ($p in $all) {
        $ppid = [int]$p.ParentProcessId
        if (-not $byParent.ContainsKey($ppid)) {
            $byParent[$ppid] = New-Object System.Collections.Generic.List[int]
        }
        $byParent[$ppid].Add([int]$p.ProcessId)
    }
    $visited = New-Object System.Collections.Generic.HashSet[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    $queue.Enqueue($RootPid)
    $null = $visited.Add($RootPid)
    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        if ($byParent.ContainsKey($cur)) {
            foreach ($child in $byParent[$cur]) {
                if ($visited.Add($child)) { $queue.Enqueue($child) }
            }
        }
    }
    $alive = New-Object System.Collections.Generic.List[int]
    foreach ($id in $visited) {
        if (Get-Process -Id $id -ErrorAction SilentlyContinue) { $alive.Add($id) }
    }
    ,$alive.ToArray()
}

function Wait-TreeGone([int]$RootPid, [int]$Ms = 10000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $Ms) {
        $alive = Get-TreePids $RootPid
        if ($alive.Count -eq 0) { return $true }
        Start-Sleep -Milliseconds 100
    }
    $false
}

function Start-Inertial([string]$Tag) {
    $log = Join-Path $profileDir 'inertial.log'
    $outFile = Join-Path $profileDir "stdout-$Tag.txt"
    $errFile = Join-Path $profileDir "stderr-$Tag.txt"
    if (Test-Path -LiteralPath $log) { Move-Item -Force $log (Join-Path $profileDir "inertial-before-$Tag.log") }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $Exe -PassThru -RedirectStandardOutput $outFile -RedirectStandardError $errFile
    $null = $p.Handle
    $launchedPids.Add($p.Id)
    $launchedProcs.Add($p)
    $script:proc = $p
    $script:hwnd = [IntPtr]::Zero
    while ($sw.Elapsed.TotalSeconds -lt $ReadyTimeoutSec) {
        $text = (Read-Shared $log) + "`n" + (Read-Shared $outFile) + "`n" + (Read-Shared $errFile)
        $m = [regex]::Match($text, '(?m)\bready(?:[ \t]+(\d+))?[ \t]*\r?$')
        if ($m.Success) {
            $wall = $sw.ElapsedMilliseconds
            $script:readyMs = $wall
            $inproc = if ($m.Groups[1].Success) { ", in-process $($m.Groups[1].Value) ms" } else { '' }
            Wait-Until {
                $h = [InertialInput]::FindMainWindow($p.Id)
                if ($h -ne [IntPtr]::Zero) { $script:hwnd = $h; return $true }
                $false
            } 'main window handle not found' 5000
            return "wall $wall ms$inproc, pid $($p.Id)"
        }
        if ($p.HasExited) { throw "exited with code $($p.ExitCode) before ready" }
        Start-Sleep -Milliseconds 10
    }
    throw "no 'ready' line in inertial.log/stdout/stderr within $ReadyTimeoutSec s"
}

function Wait-Pipe {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        try {
            $s = Get-State
            return "$(@($s.workspaces).Count) workspaces, $(@($s.tabs).Count) tabs"
        } catch {
            if ($sw.ElapsedMilliseconds -gt 15000) { throw "agent pipe not answering: $($_.Exception.Message)" }
        }
        Start-Sleep -Milliseconds 100
    }
}

function Stop-Inertial {
    Start-Sleep -Milliseconds 1500
    $pidToWait = $script:proc.Id
    try { $null = Invoke-Pipe 'quit' } catch { }
    Assert ($script:proc.WaitForExit(15000)) 'still running 15 s after quit'
    Assert (Wait-TreeGone $pidToWait 10000) 'CEF child processes still running 10 s after quit'
    Assert (Test-Path -LiteralPath (Join-Path $profileDir 'session.json')) 'no session.json written'
    "exit code $($script:proc.ExitCode)"
}

function Focus-Browser {
    $h = [InertialInput]::FindMainWindow($script:proc.Id)
    if ($h -ne [IntPtr]::Zero) { $script:hwnd = $h }
    Assert ($script:hwnd -ne [IntPtr]::Zero) 'browser window handle missing'
    $null = [InertialInput]::FocusWindow($script:hwnd)
    Start-Sleep -Milliseconds 100
}

function Click-ContentCenter {
    Focus-Browser
    if ($script:useSendInput) {
        $r = [InertialInput]::FindContentChildRect($script:hwnd)
        $cx = [int](($r.Left + $r.Right) / 2)
        $cy = [int](($r.Top + $r.Bottom) / 2)
        [InertialInput]::ClickAt($cx, $cy, $false)
        Start-Sleep -Milliseconds 120
    }
}

function Get-KeyMeta([uint16]$Vk) {
    switch ([int]$Vk) {
        0x09 { return @{ key = 'Tab'; code = 'Tab' } }
        0x0D { return @{ key = 'Enter'; code = 'Enter' } }
        0x1B { return @{ key = 'Escape'; code = 'Escape' } }
        0x31 { return @{ key = '1'; code = 'Digit1' } }
        0x32 { return @{ key = '2'; code = 'Digit2' } }
        0x33 { return @{ key = '3'; code = 'Digit3' } }
        0x43 { return @{ key = 'c'; code = 'KeyC' } }
        0x4C { return @{ key = 'l'; code = 'KeyL' } }
        0x53 { return @{ key = 's'; code = 'KeyS' } }
        0x54 { return @{ key = 't'; code = 'KeyT' } }
        0x57 { return @{ key = 'w'; code = 'KeyW' } }
        0xDB { return @{ key = '['; code = 'BracketLeft' } }
        0xDD { return @{ key = ']'; code = 'BracketRight' } }
        default { return @{ key = ''; code = '' } }
    }
}

function Send-Shortcut([uint16[]]$Mods, [uint16]$Vk, [switch]$NoRefocus) {
    if (-not $NoRefocus) { Focus-Browser }
    if ($script:useSendInput) {
        $sent = [InertialInput]::SendKeyCombo($Mods, $Vk)
        Assert ($sent -gt 0) "SendInput returned 0 for vk $Vk"
        Start-Sleep -Milliseconds 200
        return
    }
    $cdpMods = 0
    foreach ($m in $Mods) {
        if ($m -eq 0x12) { $cdpMods = $cdpMods -bor 1 }
        elseif ($m -eq 0x11) { $cdpMods = $cdpMods -bor 2 }
        elseif ($m -eq 0x10) { $cdpMods = $cdpMods -bor 8 }
    }
    $meta = Get-KeyMeta $Vk
    $down = @{
        type = 'rawKeyDown'
        modifiers = $cdpMods
        windowsVirtualKeyCode = [int]$Vk
        nativeVirtualKeyCode = [int]$Vk
        key = $meta.key
        code = $meta.code
    }
    $up = @{
        type = 'keyUp'
        modifiers = $cdpMods
        windowsVirtualKeyCode = [int]$Vk
        nativeVirtualKeyCode = [int]$Vk
        key = $meta.key
        code = $meta.code
    }
    $null = Invoke-Cdp 'Input.dispatchKeyEvent' $down
    $null = Invoke-Cdp 'Input.dispatchKeyEvent' $up
    Start-Sleep -Milliseconds 200
}

function Send-ElementClick([string]$Selector, [bool]$AltHeld = $false, [string]$TabId = '') {
    $evalArgs = @('eval')
    if ($TabId) { $evalArgs += @('--tab', $TabId) }
    $evalArgs += "JSON.stringify((()=>{const r=document.querySelector('$Selector').getBoundingClientRect();return {x:r.left+r.width/2,y:r.top+r.height/2,dpr:window.devicePixelRatio||1}})())"
    $rectJson = Invoke-Cli @evalArgs
    $pt = $rectJson | ConvertFrom-Json
    if ($script:useSendInput) {
        Focus-Browser
        $childRect = [InertialInput]::FindContentChildRect($script:hwnd)
        $sx = [int]($childRect.Left + [Math]::Round($pt.x * $pt.dpr))
        $sy = [int]($childRect.Top + [Math]::Round($pt.y * $pt.dpr))
        [InertialInput]::ClickAt($sx, $sy, $AltHeld)
        return "($sx,$sy)"
    }
    $mods = if ($AltHeld) { 1 } else { 0 }
    $cx = [double]$pt.x
    $cy = [double]$pt.y
    $null = Invoke-Cdp 'Input.dispatchMouseEvent' @{ type = 'mouseMoved'; x = $cx; y = $cy; modifiers = $mods } $TabId
    $null = Invoke-Cdp 'Input.dispatchMouseEvent' @{ type = 'mousePressed'; x = $cx; y = $cy; button = 'left'; clickCount = 1; modifiers = $mods } $TabId
    $null = Invoke-Cdp 'Input.dispatchMouseEvent' @{ type = 'mouseReleased'; x = $cx; y = $cy; button = 'left'; clickCount = 1; modifiers = $mods } $TabId
    "cdp($([int]$cx),$([int]$cy))"
}

function Send-TrustedText([string]$Text, [string]$TabId = '') {
    if ($script:useSendInput) {
        [InertialInput]::SendUnicodeText($Text)
        return
    }
    foreach ($ch in $Text.ToCharArray()) {
        $s = [string]$ch
        $null = Invoke-Cdp 'Input.dispatchKeyEvent' @{ type = 'keyDown'; text = $s; unmodifiedText = $s; key = $s } $TabId
        $null = Invoke-Cdp 'Input.dispatchKeyEvent' @{ type = 'keyUp'; key = $s } $TabId
        Start-Sleep -Milliseconds 15
    }
}

function New-ToneWav([string]$Path, [int]$Seconds = 12) {
    $sampleRate = 8000
    $numSamples = $sampleRate * $Seconds
    $bytesPerSample = 2
    $dataSize = $numSamples * $bytesPerSample
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
    $bw.Write([int](36 + $dataSize))
    $bw.Write([Text.Encoding]::ASCII.GetBytes('WAVE'))
    $bw.Write([Text.Encoding]::ASCII.GetBytes('fmt '))
    $bw.Write([int]16)
    $bw.Write([int16]1)
    $bw.Write([int16]1)
    $bw.Write([int]$sampleRate)
    $bw.Write([int]($sampleRate * $bytesPerSample))
    $bw.Write([int16]$bytesPerSample)
    $bw.Write([int16]16)
    $bw.Write([Text.Encoding]::ASCII.GetBytes('data'))
    $bw.Write([int]$dataSize)
    $twoPiF = 2.0 * [Math]::PI * 440.0 / $sampleRate
    for ($i = 0; $i -lt $numSamples; $i++) {
        $sample = [int16]([Math]::Sin($i * $twoPiF) * 1600)
        $bw.Write($sample)
    }
    $bw.Flush()
    [IO.File]::WriteAllBytes($Path, $ms.ToArray())
    $bw.Dispose()
    $ms.Dispose()
}

function New-Fixtures {
    New-Item -ItemType Directory -Force $fixtureDir | Out-Null
    $glanceTarget = Join-Path $fixtureDir 'glance-target.html'
    $glanceTargetUrl = ([Uri]$glanceTarget).AbsoluteUri
    Set-Content -Path $glanceTarget -Encoding UTF8 -Value '<!doctype html><html><head><title>Glance Target</title></head><body><h1>GLANCE-TARGET-MARKER</h1></body></html>'

    $page1 = Join-Path $fixtureDir 'page1.html'
    Set-Content -Path $page1 -Encoding UTF8 -Value @"
<!doctype html><html><head><title>E2E Page 1</title><style>
body{margin:0;padding:40px;font-family:sans-serif}
#glance-link{display:inline-block;padding:24px 48px;background:#2563eb;color:#fff;font-size:24px;text-decoration:none}
</style></head><body>
<p>E2E-PAGE1-MARKER</p>
<a id="glance-link" href="$glanceTargetUrl">Open Glance Target</a>
</body></html>
"@

    $page2 = Join-Path $fixtureDir 'page2.html'
    Set-Content -Path $page2 -Encoding UTF8 -Value '<!doctype html><html><head><title>E2E Page 2</title></head><body><p>E2E-PAGE2-MARKER</p></body></html>'

    $page3 = Join-Path $fixtureDir 'page3.html'
    Set-Content -Path $page3 -Encoding UTF8 -Value '<!doctype html><html><head><title>E2E Page 3</title></head><body><p>E2E-PAGE3-MARKER</p></body></html>'

    $textarea = Join-Path $fixtureDir 'textarea.html'
    Set-Content -Path $textarea -Encoding UTF8 -Value @'
<!doctype html><html><head><title>E2E Textarea</title><style>
html,body{margin:0;padding:8px;width:100%;height:100%;box-sizing:border-box}
#ta{width:95vw;height:80vh;box-sizing:border-box;font-size:18px;padding:16px}
</style></head><body>
<p>E2E-TEXTAREA-MARKER</p>
<textarea id="ta" autofocus>initial text</textarea>
<script>
const ta = document.getElementById('ta');
window.addEventListener('load', () => ta.focus());
window.addEventListener('focus', () => ta.focus());
</script>
</body></html>
'@

    $navTarget = Join-Path $fixtureDir 'nav-target.html'
    Set-Content -Path $navTarget -Encoding UTF8 -Value '<!doctype html><html><head><title>Nav Target</title></head><body><p>E2E-NAV-TARGET-MARKER</p></body></html>'

    $forwardPage = Join-Path $fixtureDir 'forward.html'
    Set-Content -Path $forwardPage -Encoding UTF8 -Value '<!doctype html><html><head><title>Forwarded Page</title></head><body><p>E2E-FORWARD-MARKER</p></body></html>'

    $crashPage = Join-Path $fixtureDir 'crash-check.html'
    Set-Content -Path $crashPage -Encoding UTF8 -Value '<!doctype html><html><head><title>Crash Recovery Page</title></head><body><p>E2E-CRASH-MARKER</p></body></html>'

    $toneWav = Join-Path $fixtureDir 'tone.wav'
    New-ToneWav $toneWav 20
    $audioPage = Join-Path $fixtureDir 'audio.html'
    Set-Content -Path $audioPage -Encoding UTF8 -Value @'
<!doctype html><html><head><title>E2E Audio</title></head><body>
<p>E2E-AUDIO-MARKER</p>
<audio id="aud" src="tone.wav" loop></audio>
<button id="play-btn" style="width:300px;height:100px;font-size:20px">Play Audio</button>
<script>
const aud = document.getElementById('aud');
aud.volume = 0.05;
document.getElementById('play-btn').addEventListener('click', () => aud.play());
</script>
</body></html>
'@

    $formPage = Join-Path $fixtureDir 'form.html'
    Set-Content -Path $formPage -Encoding UTF8 -Value @'
<!doctype html><html><head><title>E2E Form</title><style>
html,body{margin:0;padding:8px;width:100%;height:100%;box-sizing:border-box}
#field{width:95vw;height:80px;box-sizing:border-box;font-size:20px;padding:16px}
</style></head><body>
<p>E2E-FORM-MARKER</p>
<form id="f"><input id="field" type="text" autofocus /></form>
</body></html>
'@

    $payloadBytes = [Text.Encoding]::UTF8.GetBytes("inertial-e2e-download-payload-$downloadFileName")
    $payloadB64 = [Convert]::ToBase64String($payloadBytes)
    $downloadPage = Join-Path $fixtureDir 'download.html'
    Set-Content -Path $downloadPage -Encoding UTF8 -Value @"
<!doctype html><html><head><title>E2E Download</title></head><body>
<p>E2E-DOWNLOAD-MARKER</p>
<a id="dl" href="data:application/octet-stream;base64,$payloadB64" download="$downloadFileName" style="display:inline-block;padding:24px 48px;background:#16a34a;color:#fff;font-size:24px">Download File</a>
</body></html>
"@

    $idleUrls = New-Object System.Collections.Generic.List[string]
    for ($i = 1; $i -le 10; $i++) {
        $p = Join-Path $fixtureDir "idle-$i.html"
        Set-Content -Path $p -Encoding UTF8 -Value "<!doctype html><html><head><title>Idle Tab $i</title></head><body><p>E2E-IDLE-$i</p></body></html>"
        $idleUrls.Add(([Uri]$p).AbsoluteUri)
    }

    @{
        page1 = ([Uri]$page1).AbsoluteUri
        page2 = ([Uri]$page2).AbsoluteUri
        page3 = ([Uri]$page3).AbsoluteUri
        glanceTarget = $glanceTargetUrl
        textarea = ([Uri]$textarea).AbsoluteUri
        navTarget = ([Uri]$navTarget).AbsoluteUri
        forward = ([Uri]$forwardPage).AbsoluteUri
        crash = ([Uri]$crashPage).AbsoluteUri
        audio = ([Uri]$audioPage).AbsoluteUri
        form = ([Uri]$formPage).AbsoluteUri
        download = ([Uri]$downloadPage).AbsoluteUri
        idle = $idleUrls.ToArray()
    }
}

$VK_SHIFT = [uint16]0x10
$VK_CTRL = [uint16]0x11
$VK_ALT = [uint16]0x12
$VK_TAB = [uint16]0x09
$VK_RETURN = [uint16]0x0D
$VK_ESC = [uint16]0x1B
$VK_1 = [uint16]0x31
$VK_2 = [uint16]0x32
$VK_3 = [uint16]0x33
$VK_C = [uint16]0x43
$VK_L = [uint16]0x4C
$VK_S = [uint16]0x53
$VK_T = [uint16]0x54
$VK_W = [uint16]0x57
$VK_OEM_4 = [uint16]0xDB
$VK_OEM_6 = [uint16]0xDD

$envNames = 'INERTIAL_HOME', 'INERTIAL_AGENT', 'INERTIAL_AGENT_PIPE', 'INERTIAL_AGENT_TOKEN_FILE'
$oldEnv = @{}
foreach ($n in $envNames) { $oldEnv[$n] = [Environment]::GetEnvironmentVariable($n) }

try {
    Invoke-Step 'preflight: binaries and single-instance check' {
        Assert (Test-Path -LiteralPath $Exe) "missing browser exe: $Exe"
        Assert (Test-Path -LiteralPath $Cli) "missing CLI exe: $Cli"
        $name = [IO.Path]::GetFileNameWithoutExtension($Exe)
        $running = @(Get-Process -Name $name -ErrorAction SilentlyContinue)
        Assert ($running.Count -eq 0) "$name already running (pid $($running.Id -join ',')); refusing to start"
        "exe=$Exe, input=$($script:inputModeDesc)"
    } -Fatal

    $fx = $null
    if (-not $script:fatal) {
        New-Item -ItemType Directory -Force $profileDir | Out-Null
        $fx = New-Fixtures
        $env:INERTIAL_HOME = $profileDir
        $env:INERTIAL_AGENT = '1'
        $env:INERTIAL_AGENT_PIPE = "\\.\pipe\$pipeName"
        $env:INERTIAL_AGENT_TOKEN_FILE = Join-Path $profileDir 'agent.token'
    }

    Invoke-Step 'cold start (fresh profile)' { Start-Inertial 'run1' } -Fatal

    Invoke-Step 'agent pipe and CLI ready' {
        $info = Wait-Pipe
        $tabsOut = Invoke-Cli tabs
        Assert ([bool]$tabsOut.Trim()) 'inertial tabs returned empty output'
        "$info; CLI ok"
    } -Fatal

    Invoke-Step 'load https://example.com' {
        $null = Invoke-Cli goto 'https://example.com'
        $script:exampleSeen = ''
        Wait-Until {
            try {
                $script:exampleSeen = Invoke-Cli see
                $script:exampleSeen -match 'Example Domain'
            } catch { $false }
        } 'https://example.com did not render Example Domain' 15000 200
        $s = Get-State
        $active = $s.tabs | Where-Object { $_.id -eq $s.activeTab }
        "url=$($active.url), title=$($active.title)"
    }

    Invoke-Step 'Ctrl+T new tab' {
        $null = Invoke-Cli goto $fx.page1
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE1-MARKER' } catch { $false } } 'page1 did not load' 10000 150
        $before = Get-State
        $beforeCount = @(Get-UserTabs $before).Count
        $beforeActive = $before.activeTab
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL) $VK_T
        Wait-Until {
            $s = Get-State
            (@(Get-UserTabs $s).Count -eq $beforeCount + 1) -and ($s.activeTab -ne $beforeActive)
        } "Ctrl+T did not create and activate a new tab (count stayed $beforeCount)" 5000
        $after = Get-State
        $script:ctrlTTabId = $after.activeTab
        "tabs $beforeCount -> $(@(Get-UserTabs $after).Count), active=$($after.activeTab)"
    }

    Invoke-Step 'Ctrl+W close tab' {
        $null = Invoke-Cli goto $fx.page2
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE2-MARKER' } catch { $false } } 'page2 did not load' 10000 150
        $before = Get-State
        $closingId = $before.activeTab
        $script:closedTabId = $closingId
        $beforeCount = @(Get-UserTabs $before).Count
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL) $VK_W
        Wait-Until {
            $s = Get-State
            $tabs = @(Get-UserTabs $s)
            ($tabs.Count -eq $beforeCount - 1) -and -not ($tabs | Where-Object { $_.id -eq $closingId })
        } "Ctrl+W did not close active tab $closingId" 5000
        $after = Get-State
        "closed $closingId, tabs $beforeCount -> $(@(Get-UserTabs $after).Count)"
    }

    Invoke-Step 'Ctrl+Shift+T reopen closed tab' {
        $before = Get-State
        $beforeCount = @(Get-UserTabs $before).Count
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL, $VK_SHIFT) $VK_T
        Wait-Until {
            $s = Get-State
            $tabs = @(Get-UserTabs $s)
            ($tabs.Count -eq $beforeCount + 1) -and ($s.activeTab -eq $script:closedTabId)
        } "Ctrl+Shift+T did not reopen tab $($script:closedTabId)" 5000
        $after = Get-State
        $reopened = $after.tabs | Where-Object { $_.id -eq $after.activeTab }
        "reopened $($reopened.id) ($($reopened.url))"
    }

    Invoke-Step 'Ctrl+Tab / Ctrl+Shift+Tab cycling' {
        while (@(Get-WorkspaceTabs (Get-State) (Get-State).activeWorkspace).Count -lt 3) {
            $null = Invoke-Bridge 'tab.new' @{ url = $fx.page3 }
            Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE3-MARKER' } catch { $false } } 'page3 did not load' 10000 150
        }
        $s = Get-State
        $wsTabs = @(Get-WorkspaceTabs $s $s.activeWorkspace | ForEach-Object { $_.id })
        Assert ($wsTabs.Count -ge 3) "expected >= 3 tabs in workspace, got $($wsTabs.Count)"
        $null = Invoke-Bridge 'tab.activate' @{ id = $wsTabs[0] }
        Wait-Until { (Get-State).activeTab -eq $wsTabs[0] } 'failed to activate first tab' 3000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_TAB
        Wait-Until { (Get-State).activeTab -eq $wsTabs[1] } "Ctrl+Tab 1: expected $($wsTabs[1]), got $((Get-State).activeTab)" 4000

        Send-Shortcut @($VK_CTRL) $VK_TAB
        Wait-Until { (Get-State).activeTab -eq $wsTabs[2] } "Ctrl+Tab 2: expected $($wsTabs[2]), got $((Get-State).activeTab)" 4000

        $nextExpected = $wsTabs[3 % $wsTabs.Count]
        Send-Shortcut @($VK_CTRL) $VK_TAB
        Wait-Until { (Get-State).activeTab -eq $nextExpected } "Ctrl+Tab 3 (wrap/next): expected $nextExpected, got $((Get-State).activeTab)" 4000

        Send-Shortcut @($VK_CTRL, $VK_SHIFT) $VK_TAB
        Wait-Until { (Get-State).activeTab -eq $wsTabs[2] } "Ctrl+Shift+Tab 1: expected $($wsTabs[2]), got $((Get-State).activeTab)" 4000

        Send-Shortcut @($VK_CTRL, $VK_SHIFT) $VK_TAB
        Wait-Until { (Get-State).activeTab -eq $wsTabs[1] } "Ctrl+Shift+Tab 2: expected $($wsTabs[1]), got $((Get-State).activeTab)" 4000

        "cycled forward/wrap and backward across $($wsTabs.Count) tabs"
    }

    Invoke-Step 'Ctrl+] / Ctrl+[ workspace next/prev and wrap (page focus)' {
        $s0 = Get-State
        $wsBefore = @(Get-UserWorkspaceIds $s0)
        while ($wsBefore.Count -lt 3) {
            $idx = $wsBefore.Count + 1
            $null = Invoke-Bridge 'workspace.create' @{
                name = "e2e-ws-$idx"
                icon = "$idx"
                theme = @{ accent = '#5b8def'; gradient = @('#1e2a44', '#3b4f7a'); grain = 0; mode = 'dark' }
            }
            $wsBefore = @(Get-UserWorkspaceIds (Get-State))
        }
        $script:wsIds = $wsBefore
        foreach ($w in $script:wsIds) {
            $wt = @(Get-WorkspaceTabs (Get-State) $w)
            if ($wt.Count -eq 0) {
                $null = Invoke-Bridge 'tab.new' @{ url = $fx.page1; workspace = $w }
            }
        }
        $null = Invoke-Bridge 'workspace.switch' @{ id = $script:wsIds[0] }
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } 'failed switch to ws0' 3000
        $null = Invoke-Cli goto $fx.page1
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE1-MARKER' } catch { $false } } 'page1 did not load' 10000 150
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_6
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+] 1: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_6
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+] 2: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_6
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+] wrap: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_4
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+[ wrap: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_4
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+[ prev: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_OEM_4
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+[ prev2: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000

        "3 workspaces: next, prev, forward wrap, backward wrap ok"
    }

    Invoke-Step 'Ctrl+1..3 workspace switch (page focus)' {
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL) $VK_2
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+2: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_3
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+3: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000
        Click-ContentCenter

        Send-Shortcut @($VK_CTRL) $VK_1
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+1: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000

        "Ctrl+2, Ctrl+3, Ctrl+1 switched workspaces with page focused"
    }

    Invoke-Step 'Ctrl+] / Ctrl+[ workspace next/prev and wrap (textarea focus)' {
        foreach ($w in $script:wsIds) {
            $null = Invoke-Bridge 'workspace.switch' @{ id = $w }
            Wait-Until { (Get-State).activeWorkspace -eq $w } "switch to $w failed" 3000
            $null = Invoke-Cli goto $fx.textarea
            Wait-Until { try { (Invoke-Cli see) -match 'E2E-TEXTAREA-MARKER' } catch { $false } } "textarea page did not load in $w" 10000 150
        }
        $null = Invoke-Bridge 'workspace.switch' @{ id = $script:wsIds[0] }
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } 'switch to ws0 failed' 3000

        $focusTextarea = {
            Click-ContentCenter
            Wait-Until {
                try {
                    (Invoke-Cli eval "Boolean(document.getElementById('ta'))").Trim() -eq 'true'
                } catch { $false }
            } 'textarea #ta not present in active tab' 8000 150
            $null = Invoke-Cli eval "document.getElementById('ta').focus(); document.activeElement.tagName"
            $tag = (Invoke-Cli eval "document.activeElement ? document.activeElement.tagName : ''").Trim()
            Assert ($tag -eq 'TEXTAREA') "expected TEXTAREA focused, got '$tag'"
            $val = (Invoke-Cli eval "document.getElementById('ta').value").Trim()
            Assert ($val -eq 'initial text') "textarea value mutated to '$val'"
        }

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_6 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+] from textarea: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_6 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+] 2 from textarea: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_6 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+] wrap from textarea: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_4 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+[ wrap from textarea: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_4 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+[ prev from textarea: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_OEM_4 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+[ prev2 from textarea: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000

        "browser beat focused textarea on Ctrl+] / Ctrl+[ and both wraps"
    }

    Invoke-Step 'Ctrl+1..3 workspace switch (textarea focus)' {
        $focusTextarea = {
            Click-ContentCenter
            Wait-Until {
                try {
                    (Invoke-Cli eval "Boolean(document.getElementById('ta'))").Trim() -eq 'true'
                } catch { $false }
            } 'textarea #ta not present in active tab' 8000 150
            $null = Invoke-Cli eval "document.getElementById('ta').focus(); document.activeElement.tagName"
            $tag = (Invoke-Cli eval "document.activeElement ? document.activeElement.tagName : ''").Trim()
            Assert ($tag -eq 'TEXTAREA') "expected TEXTAREA focused, got '$tag'"
            $val = (Invoke-Cli eval "document.getElementById('ta').value").Trim()
            Assert ($val -eq 'initial text') "textarea value mutated to '$val'"
        }

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_2 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[1] } "Ctrl+2 from textarea: expected $($script:wsIds[1]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_3 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[2] } "Ctrl+3 from textarea: expected $($script:wsIds[2]), got $((Get-State).activeWorkspace)" 4000

        & $focusTextarea
        Send-Shortcut @($VK_CTRL) $VK_1 -NoRefocus
        Wait-Until { (Get-State).activeWorkspace -eq $script:wsIds[0] } "Ctrl+1 from textarea: expected $($script:wsIds[0]), got $((Get-State).activeWorkspace)" 4000
        $finalVal = (Invoke-Cli eval "document.getElementById('ta').value").Trim()
        Assert ($finalVal -eq 'initial text') "textarea value mutated after shortcuts to '$finalVal'"

        "browser beat focused textarea on Ctrl+1, Ctrl+2, Ctrl+3"
    }

    Invoke-Step 'Ctrl+L focus url/command bar and navigate' {
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL) $VK_L
        Start-Sleep -Milliseconds 400
        if ($script:useSendInput) {
            [InertialInput]::SendUnicodeText($fx.navTarget)
            Start-Sleep -Milliseconds 200
            Send-Shortcut @() $VK_RETURN -NoRefocus
        } else {
            [InertialInput]::PostTextAndEnter($script:hwnd, $fx.navTarget)
        }
        Wait-Until {
            try {
                (Invoke-Cli see) -match 'E2E-NAV-TARGET-MARKER'
            } catch { $false }
        } "Ctrl+L typing $($fx.navTarget) + Enter did not navigate (active url: $(((Get-State).tabs | Where-Object { $_.id -eq (Get-State).activeTab }).url))" 10000 150
        "navigated to $($fx.navTarget)"
    }

    Invoke-Step 'Alt+click link opens glance' {
        $null = Invoke-Cli goto $fx.page1
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE1-MARKER' } catch { $false } } 'page1 did not load' 10000 150
        $pos = Send-ElementClick '#glance-link' $true
        Wait-Until {
            $g = (Get-State).glance
            ($null -ne $g) -and ($g.url -match 'glance-target\.html')
        } "Alt+click at $pos did not open glance (glance=$((Get-State).glance | ConvertTo-Json -Compress))" 6000
        $g = (Get-State).glance
        "glance opened at $pos -> $($g.url)"
    }

    Invoke-Step 'Esc closes glance' {
        Assert ($null -ne (Get-State).glance) 'glance not open before Esc test'
        if ($script:useSendInput) {
            Send-Shortcut @() $VK_ESC
        } else {
            [InertialInput]::PostKey($script:hwnd, $VK_ESC)
            Start-Sleep -Milliseconds 250
            if ($null -ne (Get-State).glance) {
                Send-Shortcut @() $VK_ESC
            }
        }
        Wait-Until { $null -eq (Get-State).glance } "Esc did not close glance (still $((Get-State).glance | ConvertTo-Json -Compress))" 5000
        'glance closed via Esc'
    }

    Invoke-Step 'Ctrl+Alt+C compact mode toggle' {
        $initial = [bool](Get-State).compact
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL, $VK_ALT) $VK_C
        Wait-Until { [bool](Get-State).compact -eq (-not $initial) } "Ctrl+Alt+C did not toggle compact from $initial" 5000
        $mid = [bool](Get-State).compact
        Send-Shortcut @($VK_CTRL, $VK_ALT) $VK_C
        Wait-Until { [bool](Get-State).compact -eq $initial } "second Ctrl+Alt+C did not restore compact to $initial" 5000
        "compact $initial -> $mid -> $initial"
    }

    Invoke-Step 'Ctrl+Alt+S split view' {
        $s = Get-State
        $wt = @(Get-WorkspaceTabs $s $s.activeWorkspace)
        if ($wt.Count -lt 2) {
            $null = Invoke-Bridge 'tab.new' @{ url = $fx.page2 }
            Wait-Until { @(Get-WorkspaceTabs (Get-State) (Get-State).activeWorkspace).Count -ge 2 } 'failed to add second tab for split' 5000
        }
        Click-ContentCenter
        Send-Shortcut @($VK_CTRL, $VK_ALT) $VK_S
        Wait-Until {
            $sp = (Get-State).split
            ($null -ne $sp) -and (@($sp.tabIds).Count -ge 2)
        } 'Ctrl+Alt+S did not open split view' 5000
        $sp = (Get-State).split
        $detail = "layout=$($sp.layout), tabIds=$($sp.tabIds -join ',')"
        $null = Invoke-Bridge 'split.close'
        Wait-Until { $null -eq (Get-State).split } 'split.close failed' 3000
        $detail
    }

    Invoke-Step 'Shift+Esc task manager opens with rows' {
        Click-ContentCenter
        Send-Shortcut @($VK_SHIFT) $VK_ESC
        Wait-Until {
            $s = Get-State
            $active = $s.tabs | Where-Object { $_.id -eq $s.activeTab }
            $null -ne $active -and $active.url -match '^inertial://taskmanager/?$'
        } "Shift+Esc did not open inertial://taskmanager (active url: $(((Get-State).tabs | Where-Object { $_.id -eq (Get-State).activeTab }).url))" 6000
        $script:tmRows = 0
        Wait-Until {
            try {
                $cnt = (Invoke-Cli eval "document.querySelectorAll('#task-body tr').length").Trim()
                $script:tmRows = [int]$cnt
                $script:tmRows -gt 0
            } catch { $false }
        } 'task manager rendered 0 rows in #task-body' 10000 200
        $tmText = Invoke-Cli eval "Array.from(document.querySelectorAll('#task-body tr .kind-badge')).map(e=>e.textContent).join(',')"
        "opened inertial://taskmanager with $($script:tmRows) rows ($($tmText.Trim()))"
    }

    Invoke-Step 'window minimize / maximize / restore' {
        Focus-Browser
        [InertialInput]::SendSysCommand($script:hwnd, [InertialInput]::SC_MINIMIZE)
        Wait-Until { [InertialInput]::GetShowCmd($script:hwnd) -eq [InertialInput]::SW_SHOWMINIMIZED } "window did not minimize (showCmd=$([InertialInput]::GetShowCmd($script:hwnd)))" 5000
        $minCmd = [InertialInput]::GetShowCmd($script:hwnd)

        [InertialInput]::SendSysCommand($script:hwnd, [InertialInput]::SC_MAXIMIZE)
        Wait-Until { [InertialInput]::GetShowCmd($script:hwnd) -eq [InertialInput]::SW_SHOWMAXIMIZED } "window did not maximize (showCmd=$([InertialInput]::GetShowCmd($script:hwnd)))" 5000
        $maxCmd = [InertialInput]::GetShowCmd($script:hwnd)

        [InertialInput]::SendSysCommand($script:hwnd, [InertialInput]::SC_RESTORE)
        Wait-Until { [InertialInput]::GetShowCmd($script:hwnd) -eq [InertialInput]::SW_SHOWNORMAL } "window did not restore (showCmd=$([InertialInput]::GetShowCmd($script:hwnd)))" 5000
        $restCmd = [InertialInput]::GetShowCmd($script:hwnd)
        Focus-Browser
        "GetWindowPlacement showCmd: min=$minCmd, max=$maxCmd, restore=$restCmd"
    }

    Invoke-Step 'second launch with URL forwards into running instance' {
        $beforeIds = @(Get-UserTabs (Get-State) | ForEach-Object { $_.id })
        $p2 = Start-Process -FilePath $Exe -ArgumentList $fx.forward -PassThru
        $null = $p2.Handle
        $launchedPids.Add($p2.Id)
        $launchedProcs.Add($p2)
        Assert ($p2.WaitForExit(15000)) 'second launch process did not exit within 15 s'
        Wait-Until {
            $s = Get-State
            $match = @(Get-UserTabs $s | Where-Object { ($beforeIds -notcontains $_.id) -and ($_.url -match 'forward\.html') })
            $match.Count -gt 0
        } 'forwarded URL did not open in running instance' 8000
        $s = Get-State
        $fwdTab = Get-UserTabs $s | Where-Object { ($beforeIds -notcontains $_.id) -and ($_.url -match 'forward\.html') } | Select-Object -First 1
        Wait-Until { try { (Invoke-Cli see --tab $fwdTab.id) -match 'E2E-FORWARD-MARKER' } catch { $false } } 'forwarded tab did not render marker' 10000 150
        "second pid $($p2.Id) exited $($p2.ExitCode); opened tab $($fwdTab.id) ($($fwdTab.url))"
    }

    Invoke-Step 'download link triggers download without crashing' {
        $null = Invoke-Bridge 'tab.new' @{ url = $fx.download }
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-DOWNLOAD-MARKER' } catch { $false } } 'download fixture did not load' 10000 150
        $dlTabId = (Get-State).activeTab
        $expectedPath = Join-Path $downloadsDir $downloadFileName
        if (Test-Path -LiteralPath $expectedPath) { Remove-Item -Force $expectedPath -ErrorAction SilentlyContinue }
        $pos = Send-ElementClick '#dl' $false $dlTabId
        $landedFile = $null
        $sw = [Diagnostics.Stopwatch]::StartNew()
        while ($sw.ElapsedMilliseconds -lt 8000) {
            if (Test-Path -LiteralPath $expectedPath) { $landedFile = $expectedPath; break }
            $matches = @(Get-ChildItem -LiteralPath $downloadsDir -Filter ($downloadFileName.Replace('.bin', '*.bin')) -ErrorAction SilentlyContinue)
            if ($matches.Count -gt 0) { $landedFile = $matches[0].FullName; break }
            Start-Sleep -Milliseconds 150
        }
        Assert (-not $script:proc.HasExited) 'browser crashed after triggering download'
        $s = Get-State
        Assert ($null -ne $s) 'agent pipe stopped responding after download'
        Assert ($null -ne ($s.tabs | Where-Object { $_.id -eq $dlTabId })) 'download tab disappeared'
        Assert ($null -ne $landedFile) "browser stayed alive, but download file $downloadFileName never appeared in $downloadsDir after click at $pos"
        $size = (Get-Item -LiteralPath $landedFile).Length
        "downloaded $downloadFileName ($size bytes) via click $pos; browser alive"
    }

    Invoke-Step 'audio-playing tab is not slept' {
        $null = Invoke-Bridge 'tab.new' @{ url = $fx.page2 }
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-PAGE2-MARKER' } catch { $false } } 'baseline page did not load' 10000 150
        $baselineTabId = (Get-State).activeTab

        $null = Invoke-Bridge 'tab.new' @{ url = $fx.audio }
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-AUDIO-MARKER' } catch { $false } } 'audio fixture did not load' 10000 150
        $audioTabId = (Get-State).activeTab

        $null = Invoke-Cli eval --tab $audioTabId "document.getElementById('aud').play().then(()=>'playing')"
        Wait-Until {
            $t = (Get-State).tabs | Where-Object { $_.id -eq $audioTabId }
            $null -ne $t -and [bool]$t.audible
        } 'audio tab did not report audible=true in state' 8000 150

        $null = Invoke-Bridge 'tab.new' @{ url = $fx.page3 }
        Wait-Until { (Get-State).activeTab -ne $audioTabId } 'failed to switch away from audio tab' 5000

        $null = Invoke-Bridge 'tab.sleep' @{ id = $baselineTabId }
        Wait-Until {
            $t = (Get-State).tabs | Where-Object { $_.id -eq $baselineTabId }
            $t.sleep -eq 'discarded'
        } 'baseline non-audible background tab could not be slept' 5000

        $sleepErr = ''
        try {
            $null = Invoke-Bridge 'tab.sleep' @{ id = $audioTabId }
        } catch {
            $sleepErr = $_.Exception.Message
        }
        $afterAudio = (Get-State).tabs | Where-Object { $_.id -eq $audioTabId }
        Assert ($afterAudio.sleep -eq 'live') "audible tab was slept to $($afterAudio.sleep) instead of staying live"
        $null = Invoke-Cli eval --tab $audioTabId "document.getElementById('aud').pause()"
        $null = Invoke-Bridge 'tab.close' @{ id = $audioTabId }
        "baseline slept=discarded; audible tab stayed live (rejected: $sleepErr)"
    }

    Invoke-Step 'tab with typed form text is not discarded' {
        $null = Invoke-Bridge 'tab.new' @{ url = $fx.form }
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-FORM-MARKER' } catch { $false } } 'form fixture did not load' 10000 150
        $formTabId = (Get-State).activeTab

        $null = Send-ElementClick '#field' $false $formTabId
        Start-Sleep -Milliseconds 150
        Send-TrustedText 'unsaved-e2e-draft' $formTabId
        Start-Sleep -Milliseconds 250
        $val = (Invoke-Cli eval --tab $formTabId "document.getElementById('field').value").Trim()
        Assert ($val -match 'unsaved-e2e-draft') "form input value was '$val', expected unsaved-e2e-draft"

        $null = Invoke-Bridge 'tab.new' @{ url = $fx.page1 }
        Wait-Until { (Get-State).activeTab -ne $formTabId } 'failed to switch away from form tab' 5000

        $sleepErr = ''
        try {
            $null = Invoke-Bridge 'tab.sleep' @{ id = $formTabId }
        } catch {
            $sleepErr = $_.Exception.Message
        }
        $afterForm = (Get-State).tabs | Where-Object { $_.id -eq $formTabId }
        Assert ($afterForm.sleep -eq 'live') "form tab with unsaved text was slept to $($afterForm.sleep)"
        "form tab stayed live after trusted typing (value='$val', rejected: $sleepErr)"
    }

    $script:expectNormal = $null
    Invoke-Step 'normal quit for session restore' {
        $null = Invoke-Bridge 'workspace.switch' @{ id = $script:wsIds[0] }
        $s = Get-State
        $wt = @(Get-WorkspaceTabs $s $script:wsIds[0])
        $null = Invoke-Bridge 'tab.activate' @{ id = $wt[0].id }
        Start-Sleep -Milliseconds 300
        $s = Get-State
        $script:expectNormal = @{
            ws = $s.activeWorkspace
            tab = $s.activeTab
            ids = @(Get-UserTabs $s | ForEach-Object { $_.id } | Sort-Object)
        }
        Stop-Inertial
    } -Fatal

    Invoke-Step 'cold start (restore)' { Start-Inertial 'run2' } -Fatal

    Invoke-Step 'session restore after normal quit (only active tab live)' {
        $null = Wait-Pipe
        $s = Get-State
        $e = $script:expectNormal
        Assert ($s.activeWorkspace -eq $e.ws) "activeWorkspace $($s.activeWorkspace), expected $($e.ws)"
        Assert ($s.activeTab -eq $e.tab) "activeTab $($s.activeTab), expected $($e.tab)"
        $tabs = @(Get-UserTabs $s)
        $ids = @($tabs | ForEach-Object { $_.id } | Sort-Object)
        Assert (($ids -join ',') -eq ($e.ids -join ',')) "restored tabs ($($ids.Count)) differ from saved ($($e.ids.Count))"
        $live = @($tabs | Where-Object { $_.sleep -eq 'live' })
        Assert ($live.Count -eq 1 -and $live[0].id -eq $e.tab) "expected only active tab $($e.tab) live, got: $(($live | ForEach-Object { $_.id }) -join ',')"
        "$($ids.Count) tabs restored across $(@(Get-UserWorkspaceIds $s).Count) workspaces, 1 live ($($e.tab))"
    }

    Invoke-Step 'session restore after hard kill (crash recovery, only active tab live)' {
        $null = Invoke-Bridge 'tab.new' @{ url = $fx.crash }
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-CRASH-MARKER' } catch { $false } } 'crash marker page did not load' 10000 150
        Start-Sleep -Milliseconds 2000
        $s = Get-State
        $expectCrash = @{
            ws = $s.activeWorkspace
            tab = $s.activeTab
            ids = @(Get-UserTabs $s | ForEach-Object { $_.id } | Sort-Object)
        }
        $killPid = $script:proc.Id
        Stop-Process -Id $killPid -Force
        Assert ($script:proc.WaitForExit(10000)) "hard-killed pid $killPid did not exit"
        if (-not (Wait-TreeGone $killPid 6000)) {
            $lingering = Get-TreePids $killPid
            foreach ($cid in $lingering) {
                Stop-Process -Id $cid -Force -ErrorAction SilentlyContinue
            }
            $null = Wait-TreeGone $killPid 5000
        }
        $launchDetail = Start-Inertial 'run3'
        $null = Wait-Pipe
        $after = Get-State
        Assert ($after.activeWorkspace -eq $expectCrash.ws) "after crash activeWorkspace $($after.activeWorkspace), expected $($expectCrash.ws)"
        Assert ($after.activeTab -eq $expectCrash.tab) "after crash activeTab $($after.activeTab), expected $($expectCrash.tab)"
        $tabs = @(Get-UserTabs $after)
        $ids = @($tabs | ForEach-Object { $_.id } | Sort-Object)
        Assert (($ids -join ',') -eq ($expectCrash.ids -join ',')) "after crash restored tabs ($($ids.Count)) differ from pre-crash ($($expectCrash.ids.Count))"
        $live = @($tabs | Where-Object { $_.sleep -eq 'live' })
        Assert ($live.Count -eq 1 -and $live[0].id -eq $expectCrash.tab) "after crash expected only active tab $($expectCrash.tab) live, got: $(($live | ForEach-Object { $_.id }) -join ',')"
        "killed pid $killPid, relaunched ($launchDetail), restored $($ids.Count) tabs, 1 live ($($expectCrash.tab))"
    }

    Invoke-Step 'idle CPU over 20s with 10 tabs open' {
        $s = Get-State
        $ws = $s.activeWorkspace
        foreach ($t in @(Get-UserTabs $s)) {
            if ($t.id -ne $s.activeTab) {
                try { $null = Invoke-Bridge 'tab.close' @{ id = $t.id } } catch { }
            }
        }
        $null = Invoke-Cli goto $fx.idle[0]
        Wait-Until { try { (Invoke-Cli see) -match 'E2E-IDLE-1' } catch { $false } } 'idle-1 did not load' 10000 150
        for ($i = 1; $i -lt 10; $i++) {
            $null = Invoke-Bridge 'tab.new' @{ url = $fx.idle[$i]; workspace = $ws }
            $expectedMarker = "E2E-IDLE-$($i + 1)"
            Wait-Until { try { (Invoke-Cli see) -match $expectedMarker } catch { $false } } "idle-$($i + 1) did not load" 10000 150
        }
        $count = @(Get-UserTabs (Get-State)).Count
        Assert ($count -eq 10) "expected 10 open tabs, got $count"
        Start-Sleep -Seconds 3

        $sampleTree = {
            $pids = Get-TreePids $script:proc.Id
            $map = @{}
            foreach ($id in $pids) {
                $pr = Get-Process -Id $id -ErrorAction SilentlyContinue
                if ($pr) {
                    try { $map[$id] = $pr.TotalProcessorTime.TotalSeconds } catch { }
                }
            }
            $map
        }

        $t0 = & $sampleTree
        $sw = [Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds 20
        $sw.Stop()
        $t1 = & $sampleTree

        $deltaCpu = 0.0
        foreach ($id in $t1.Keys) {
            if ($t0.ContainsKey($id)) {
                $d = $t1[$id] - $t0[$id]
                if ($d -gt 0) { $deltaCpu += $d }
            } else {
                $deltaCpu += $t1[$id]
            }
        }
        $wallSec = $sw.Elapsed.TotalSeconds
        $cores = [Environment]::ProcessorCount
        $sysPct = ($deltaCpu / ($wallSec * $cores)) * 100.0
        $corePct = ($deltaCpu / $wallSec) * 100.0
        "{0:F2}% system ({1:F2}% of 1 core), {2:F2}s CPU over {3:F1}s across {4} procs, {5} tabs" -f $sysPct, $corePct, $deltaCpu, $wallSec, $t1.Count, $count
    }

    Invoke-Step 'clean quit at end' { Stop-Inertial }
}
catch {
    Add-Result 'harness' 'FAIL' $_.Exception.Message
}
finally {
    $ErrorActionPreference = 'Continue'
    foreach ($pidItem in $launchedPids) {
        $alive = Get-TreePids $pidItem
        if ($alive.Count -gt 0) {
            cmd /c "taskkill /T /F /PID $pidItem >nul 2>&1"
        }
    }
    foreach ($p in $launchedProcs) {
        if ($p -and -not $p.HasExited) {
            try { $p.Kill() } catch { }
            Add-Result "force-killed pid $($p.Id)" 'FAIL' 'e2e-launched process still alive in finally'
        }
    }
    foreach ($n in $envNames) { [Environment]::SetEnvironmentVariable($n, $oldEnv[$n]) }
    $dlPattern = $downloadFileName.Replace('.bin', '*.bin')
    Get-ChildItem -LiteralPath $downloadsDir -Filter $dlPattern -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    if (Test-Path -LiteralPath $profileDir) {
        Remove-Item -Recurse -Force $profileDir -ErrorAction SilentlyContinue
    }
}

$failed = @($results | Where-Object { $_.Result -eq 'FAIL' }).Count
$skipped = @($results | Where-Object { $_.Result -eq 'SKIP' }).Count
$passed = @($results | Where-Object { $_.Result -eq 'PASS' }).Count
$results | Format-Table -AutoSize -Wrap | Out-String -Width 240 | Write-Host
Write-Host ("Summary: {0} PASS, {1} FAIL, {2} SKIP" -f $passed, $failed, $skipped)
exit $(if ($failed -gt 0) { 1 } else { 0 })
