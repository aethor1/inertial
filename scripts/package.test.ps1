$ErrorActionPreference = 'Stop'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ('inertial-package-test-' + [guid]::NewGuid().ToString('N'))
$scriptPath = Join-Path $fixture 'scripts/package.ps1'
foreach ($dir in 'scripts', 'ui', 'installer', 'target/debug/build/cef-dll-sys-active/out', 'target/debug/build/cef-dll-sys-decoy/out', 'cef/active/locales', 'cef/decoy/locales') {
    New-Item -ItemType Directory -Path (Join-Path $fixture $dir) -Force | Out-Null
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'package.ps1') -Destination $scriptPath
foreach ($file in 'LICENSE', 'installer/CEF-LICENSE.txt', 'ui/app.js', 'target/debug/inertial-browser.exe', 'target/debug/inertial.exe', 'target/debug/inertial.dll') {
    Set-Content -LiteralPath (Join-Path $fixture $file) -Value 'fixture'
}
foreach ($kind in 'active', 'decoy') {
    $runtime = Join-Path $fixture "cef/$kind"
    foreach ($file in 'libcef.dll', 'bootstrap.exe', 'icudtl.dat', 'CREDITS.html', 'locales/en-US.pak') {
        Set-Content -LiteralPath (Join-Path $runtime $file) -Value $kind
    }
    $version = if ($kind -eq 'active') { '158.0.6' } else { '157.0.4' }
    @{ name = "cef_binary_$version+g123+chromium-158_windows64_minimal.tar.bz2" } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $runtime 'archive.json')
}
$cefId = 'registry+https://github.com/rust-lang/crates.io-index#cef-dll-sys@158.0.0+158.0.6'
$metadataJson = @{
    target_directory = (Join-Path $fixture 'target')
    packages = @(
        @{ name = 'inertial'; targets = @(@{ name = 'inertial-browser'; kind = @('bin') }) },
        @{ name = 'inertial-cli'; targets = @(@{ name = 'inertial'; kind = @('bin') }) },
        @{ name = 'cef-dll-sys'; id = $cefId; version = '158.0.0+158.0.6' }
    )
} | ConvertTo-Json -Depth 10 -Compress
$buildJson = @{ reason = 'build-script-executed'; package_id = $cefId; linked_paths = @('', "native=$(Join-Path $fixture 'target/debug/build/cef-dll-sys-active/out')", "native=$(Join-Path $fixture 'cef/active')"); out_dir = (Join-Path $fixture 'target/debug/build/cef-dll-sys-active/out') } | ConvertTo-Json -Compress
function cl.exe {}
function cargo {
    $global:LASTEXITCODE = 0
    if ($args[0] -eq 'metadata') { $metadataJson }
    elseif ($args[0] -eq 'build') { $buildJson }
    else { throw "Unexpected cargo command $args" }
}
function Expect-Failure([scriptblock]$Action, [string]$Pattern) {
    $failed = $false
    try { & $Action }
    catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        $failed = $true
    }
    if (-not $failed) { throw "Expected failure: $Pattern" }
}
& $scriptPath -CargoProfile debug
if ((Get-Content -Raw -LiteralPath (Join-Path $fixture 'dist/Inertial/libcef.dll')).Trim() -ne 'active') { throw 'Packaged the wrong CEF runtime' }
if ((Get-Content -Raw -LiteralPath (Join-Path $fixture 'dist/Inertial/inertial.exe')).Trim() -ne 'active') { throw 'Packaged the wrong bootstrap' }
& $scriptPath -CargoProfile debug -SkipBuild
Set-Content -LiteralPath (Join-Path $fixture 'target/debug/inertial-browser.exe') -Value 'changed'
& $scriptPath -CargoProfile debug -SkipBuild
Set-Content -LiteralPath (Join-Path $fixture 'target/debug/inertial-browser.exe') -Value 'fixture'
@{ name = 'cef_binary_999.0.0+wrong_windows64_minimal.tar.bz2' } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $fixture 'cef/active/archive.json')
Expect-Failure { & $scriptPath -CargoProfile debug -SkipBuild } 'does not match dependency version'
Remove-Item -LiteralPath (Join-Path $fixture 'target/debug/inertial-browser.exe.cef.json')
Expect-Failure { & $scriptPath -CargoProfile debug -SkipBuild } 'No verified CEF receipt'
$buildJson = @{ reason = 'build-script-executed'; package_id = 'wrong'; linked_paths = @("native=$(Join-Path $fixture 'cef/decoy')"); out_dir = (Join-Path $fixture 'target/debug/build/cef-dll-sys-decoy/out') } | ConvertTo-Json -Compress
Expect-Failure { & $scriptPath -CargoProfile debug } 'active cef-dll-sys build output'
Write-Output 'PASS: active output, cached receipt, changed binary, wrong version, missing receipt, wrong build output'
