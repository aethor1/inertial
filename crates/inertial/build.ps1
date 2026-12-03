$ErrorActionPreference = 'Stop'
$env:CARGO_TARGET_DIR = 'C:/Users/azmel/AppData/Local/Temp/claude/0da4043a523f9614/6d03807d-656e-4448-89db-a093f6407063/scratchpad/target'
$env:PATH = 'C:/Program Files (x86)/Microsoft Visual Studio/Installer;' + $env:PATH
cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul && set' | ForEach-Object {
    if ($_ -match '^([^=]+)=(.*)$') {
        [Environment]::SetEnvironmentVariable($matches[1], $matches[2], 'Process')
    }
}
if ($LASTEXITCODE -ne 0) { throw 'MSVC environment initialization failed' }
$env:INERTIAL_CMAKE_EXE = (Get-Command cmake.exe).Source
$env:CMAKE = Join-Path $PSScriptRoot 'cmake.cmd'
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    cargo build -p inertial -p inertial-cli
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
    cargo test -p inertial-cli
    if ($LASTEXITCODE -ne 0) { throw 'CLI tests failed' }
} finally {
    Pop-Location
}
