<#
.SYNOPSIS
  Builds the CabPilot Companion desktop app (release) and copies it to dist/.

.DESCRIPTION
  Writes dist\cabpilot-desktop\ with cabpilot-<version>.exe and cabpilot_telemetry.dll. The
  folder is emptied first, so it only ever holds the latest build. The map builder is inside the exe (it
  runs itself with --map-build). The companion installs cabpilot_telemetry.dll from its own folder into
  the game, so the two must stay together, and the dll keeps its plain name.

.PARAMETER DebugBuild
  Build the debug profile instead (a console window stays open, nothing is optimized).
#>
[CmdletBinding()]
param(
    [switch]$DebugBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$profileDir = if ($DebugBuild) { 'debug' } else { 'release' }

$versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
$version = $versionLine.Matches[0].Groups[1].Value

Push-Location $root
try {
    $cargoArguments = @('build', '-p', 'cabpilot-desktop', '-p', 'telemetry-plugin')
    if (-not $DebugBuild) { $cargoArguments += '--release' }
    Write-Host "==> cargo $($cargoArguments -join ' ')"
    # cargo reports progress on stderr; only its exit code says whether it failed.
    $ErrorActionPreference = 'Continue'
    & cargo @cargoArguments
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw "cargo failed (exit code $LASTEXITCODE)" }
} finally {
    Pop-Location
}

$out = Join-Path $root 'dist\cabpilot-desktop'
# A running copy holds its exe open; stop before anything is deleted.
$running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($out, [StringComparison]::OrdinalIgnoreCase) }
if ($running) {
    throw "CabPilot is running from $out (process $($running[0].Id)). Quit it from the tray icon, then run this again."
}
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
$appName = if ($DebugBuild) { "cabpilot-$version-debug.exe" } else { "cabpilot-$version.exe" }
$files = @{ 'cabpilot.exe' = $appName; 'cabpilot_telemetry.dll' = 'cabpilot_telemetry.dll' }
foreach ($name in $files.Keys) {
    $source = Join-Path $root "target\$profileDir\$name"
    if (-not (Test-Path $source)) { throw "Missing $source after the build" }
    Copy-Item $source (Join-Path $out $files[$name])
}

Write-Host ''
Get-ChildItem $out | ForEach-Object { Write-Host ('{0}  ({1:N1} MiB)' -f $_.FullName, ($_.Length / 1MB)) }
