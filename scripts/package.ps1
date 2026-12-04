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
        $buildArgs = @('build', '-p', 'inertial', '-p', 'inertial-cli', '--locked')
        if ($CargoProfile -eq 'release') { $buildArgs += '--release' }
        else { $buildArgs += @('--profile', $(if ($CargoProfile -eq 'debug') { 'dev' } else { $CargoProfile })) }
        & cargo @buildArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    }

    $metadataJson = & cargo metadata --format-version 1 --no-deps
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

    $output = Get-ChildItem -LiteralPath (Join-Path $profileDir 'build') -Directory |
        Where-Object { $_.Name -like 'cef-dll-sys-*' } |
        ForEach-Object { Get-Item -LiteralPath (Join-Path $_.FullName 'output') -ErrorAction SilentlyContinue } |
        Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
    if ($output) {
        $cefLine = Get-Content -LiteralPath $output.FullName | Where-Object { $_ -like 'cargo::metadata=CEF_DIR=*' } | Select-Object -Last 1
        if (-not $cefLine) { throw "No CEF_DIR metadata in $($output.FullName)" }
        $cefDir = $cefLine.Substring('cargo::metadata=CEF_DIR='.Length)
    } elseif ($env:CEF_PATH -and (Test-Path -LiteralPath $env:CEF_PATH)) {
        $fullMetaJson = & cargo metadata --format-version 1
        if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed with exit code $LASTEXITCODE" }
        $cefPkg = ($fullMetaJson | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'cef-dll-sys' } | Select-Object -First 1
        $cefVer = if ($cefPkg) { ($cefPkg.version -split '\+', 2)[-1] } else { $null }
        $cefDlls = @(Get-ChildItem -LiteralPath $env:CEF_PATH -Recurse -File -Filter libcef.dll | Sort-Object LastWriteTimeUtc -Descending)
        $cefDll = if ($cefVer) {
            $verPattern = "(^|[\\/._-])$([regex]::Escape($cefVer))($|[\\/+_-])"
            $cefDlls | Where-Object { $_.DirectoryName -match $verPattern } | Select-Object -First 1
        }
        if (-not $cefDll) { $cefDll = $cefDlls | Select-Object -First 1 }
        if ($cefDll) { $cefDir = $cefDll.DirectoryName }
    }
    if (-not $cefDir) { throw "No cef-dll-sys build output found in $profileDir and no libcef.dll under CEF_PATH" }
    foreach ($name in 'libcef.dll', 'icudtl.dat') {
        if (-not (Test-Path -LiteralPath (Join-Path $cefDir $name) -PathType Leaf)) { throw "Missing CEF runtime file $name in $cefDir" }
    }

    $dist = [IO.Path]::GetFullPath((Join-Path $root 'dist\Inertial'))
    if ((Split-Path -Parent $dist) -ne (Join-Path $root 'dist')) { throw "Unexpected package directory $dist" }
    if (Test-Path -LiteralPath $dist) { Remove-Item -LiteralPath $dist -Recurse -Force }
    New-Item -ItemType Directory -Path $dist | Out-Null
    Copy-Item -LiteralPath $binaries['inertial'] -Destination (Join-Path $dist 'inertial.exe')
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
