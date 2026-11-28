$ErrorActionPreference = "Stop"

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$winLibs = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.*\mingw64\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName

$parts = @($cargoBin)
if ($winLibs) { $parts += $winLibs }
$parts += $env:PATH
$env:PATH = ($parts -join ";")

# Avoid GNU windres choking on spaces in workspace paths
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "zeor-ide-target"

npx tauri build
