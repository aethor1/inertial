param(
    [string]$CargoProfile = 'release',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))

Push-Location $root
try {
    if (-not $SkipBuild -and -not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        $env:PATH = (Split-Path -Parent $vswhere) + ';' + $env:PATH
        $vsPath = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($LASTEXITCODE -ne 0) { throw "vswhere failed with exit code $LASTEXITCODE" }
        if (-not $vsPath) { throw 'Visual Studio C++ build tools were not found' }
        $vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
        if (-not (Test-Path -LiteralPath $vcvars -PathType Leaf)) { throw "Missing $vcvars" }
        $vcEnv = & $env:ComSpec /d /s /c ('call "' + $vcvars + '" >nul && set')
        if ($LASTEXITCODE -ne 0) { throw "vcvars64 failed with exit code $LASTEXITCODE" }
        foreach ($line in $vcEnv) {
            if ($line -match '^([^=]+)=(.*)$') { Set-Item -LiteralPath "Env:$($Matches[1])" -Value $Matches[2] }
        }
        if (-not (Get-Command cl.exe -ErrorAction SilentlyContinue)) { throw 'vcvars64 did not put cl.exe on PATH' }
    }

    if (-not $SkipBuild) {
        $buildArgs = @('build', '-p', 'inertial', '-p', 'inertial-cli', '--locked', '--message-format=json-render-diagnostics')
        if ($CargoProfile -eq 'release') { $buildArgs += '--release' }
        else { $buildArgs += @('--profile', $(if ($CargoProfile -eq 'debug') { 'dev' } else { $CargoProfile })) }
        $buildMessages = @(& cargo @buildArgs | ForEach-Object {
            $message = $_ | ConvertFrom-Json
            if ($message.reason -eq 'compiler-message' -and $message.message.rendered) { Write-Host $message.message.rendered }
            $message
        })
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    }

    $metadataJson = & cargo metadata --format-version 1 --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed with exit code $LASTEXITCODE" }
    $metadata = $metadataJson | ConvertFrom-Json
    $profileDir = Join-Path $metadata.target_directory $(if ($CargoProfile -eq 'dev') { 'debug' } else { $CargoProfile })
    $binaries = @{}
    foreach ($packageName in 'inertial', 'inertial-cli') {
        $package = $metadata.packages | Where-Object { $_.name -eq $packageName }
        $bins = @($package.targets | Where-Object { $_.kind -contains 'bin' })
        if ($bins.Count -ne 1) { throw "Expected one binary target for $packageName" }
        $binaries[$packageName] = Join-Path $profileDir ($bins[0].name + '.exe')
        if (-not (Test-Path -LiteralPath $binaries[$packageName] -PathType Leaf)) { throw "Missing $($binaries[$packageName])" }
    }

    $cefPackages = @($metadata.packages | Where-Object { $_.name -eq 'cef-dll-sys' })
    if ($cefPackages.Count -ne 1) { throw 'Expected one resolved cef-dll-sys dependency' }
    $cefPkg = $cefPackages[0]
    $cefVersion = ($cefPkg.version -split '\+', 2)[-1]
    $receiptPath = $binaries['inertial'] + '.cef.json'
    if ($SkipBuild) {
        if (-not (Test-Path -LiteralPath $receiptPath -PathType Leaf)) { throw 'No verified CEF receipt; run package.ps1 without -SkipBuild first' }
        $receipt = Get-Content -Raw -LiteralPath $receiptPath | ConvertFrom-Json
        if ($receipt.packageId -ne $cefPkg.id) { throw 'CEF receipt does not match the cef-dll-sys dependency; run without -SkipBuild' }
        $cefDir = $receipt.cefDir
    } else {
        $cefBuild = @($buildMessages |
            Where-Object { $_.reason -eq 'build-script-executed' -and $_.package_id -eq $cefPkg.id })
        if ($cefBuild.Count -ne 1) { throw 'Could not identify the active cef-dll-sys build output' }
        $output = Join-Path (Split-Path -Parent $cefBuild[0].out_dir) 'output'
        $cefLine = Get-Content -LiteralPath $output | Where-Object { $_ -like 'cargo::metadata=CEF_DIR=*' } | Select-Object -Last 1
        if (-not $cefLine) { throw "No CEF_DIR metadata in $output" }
        $cefDir = $cefLine.Substring('cargo::metadata=CEF_DIR='.Length)
    }
    $archive = Get-Content -Raw -LiteralPath (Join-Path $cefDir 'archive.json') | ConvertFrom-Json
    if ($archive.name -notmatch ('^cef_binary_' + [regex]::Escape($cefVersion) + '(\+|_|$)')) { throw "CEF runtime does not match dependency version $cefVersion" }
    foreach ($name in 'libcef.dll', 'icudtl.dat') {
        if (-not (Test-Path -LiteralPath (Join-Path $cefDir $name) -PathType Leaf)) { throw "Missing CEF runtime file $name in $cefDir" }
    }
    if (-not $SkipBuild) {
        @{ packageId = $cefPkg.id; cefDir = $cefDir } | ConvertTo-Json | Set-Content -LiteralPath $receiptPath
    }

    $dist = [IO.Path]::GetFullPath((Join-Path $root 'dist\Inertial'))
    if ((Split-Path -Parent $dist) -ne (Join-Path $root 'dist')) { throw "Unexpected package directory $dist" }
    if (Test-Path -LiteralPath $dist) { Remove-Item -LiteralPath $dist -Recurse -Force }
    New-Item -ItemType Directory -Path $dist | Out-Null
    $clientDll = Join-Path (Split-Path -Parent $binaries['inertial']) 'inertial.dll'
    if (-not (Test-Path -LiteralPath $clientDll -PathType Leaf)) { throw "Missing $clientDll" }
    Copy-Item -LiteralPath (Join-Path $cefDir 'bootstrap.exe') -Destination (Join-Path $dist 'inertial.exe')
    Copy-Item -LiteralPath $clientDll -Destination (Join-Path $dist 'inertial.dll')
    New-Item -ItemType Directory -Path (Join-Path $dist 'bin') | Out-Null
    Copy-Item -LiteralPath $binaries['inertial-cli'] -Destination (Join-Path $dist 'bin\inertial.exe')
    Get-ChildItem -LiteralPath $cefDir -File |
        Where-Object { $_.Extension -in '.dll', '.pak' -or $_.Name -in 'icudtl.dat', 'v8_context_snapshot.bin', 'vk_swiftshader_icd.json' } |
        Copy-Item -Destination $dist
    Copy-Item -LiteralPath (Join-Path $cefDir 'locales') -Destination $dist -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $root 'ui') -Destination $dist -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $dist 'LICENSE.txt')
    $licenses = Join-Path $dist 'licenses'
    New-Item -ItemType Directory -Path $licenses | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'installer\CEF-LICENSE.txt') -Destination $licenses
    Copy-Item -LiteralPath (Join-Path $cefDir 'CREDITS.html') -Destination (Join-Path $licenses 'CHROMIUM-CREDITS.html')
    $size = (Get-ChildItem -LiteralPath $dist -Recurse -File | Measure-Object -Property Length -Sum).Sum
    Write-Host "Packaged: $dist"
    Write-Host ('Total size: {0:N2} MiB ({1:N0} bytes)' -f ($size / 1MB), $size)
}
finally {
    Pop-Location
}
