<#
.SYNOPSIS
  Builds the CabPilot desktop app (release) and copies it to dist/.

.DESCRIPTION
  Writes dist\cabpilot-desktop\ with cabpilot-<version>.exe, cabpilot_telemetry.dll and the licenses. The
  folder is emptied first, so it only ever holds the latest build. The map builder is inside the exe (it
  runs itself with --map-build). The companion installs cabpilot_telemetry.dll from its own folder into
  the game, so the two must stay together, and the dll keeps its plain name.

  The Visual C++ runtime is linked into both files, so they run on a PC that does not have it. That build
  has a target folder of its own (target\x86_64-pc-windows-msvc) and leaves the usual one alone.

.PARAMETER DebugBuild
  Build the debug profile instead (a console window stays open, nothing is optimized).
#>
[CmdletBinding()]
param(
    [switch]$DebugBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$profileDir = if ($DebugBuild) { 'debug' } else { 'release' }

$versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
$version = $versionLine.Matches[0].Groups[1].Value

Push-Location $root
$flagsName = 'CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS'
$flagsBefore = [Environment]::GetEnvironmentVariable($flagsName)
try {
    # /Brepro: no build time in the files. The app offers a plugin update whenever the bytes differ.
    [Environment]::SetEnvironmentVariable($flagsName, "$flagsBefore -C target-feature=+crt-static -C link-arg=/Brepro".Trim())
    # One at a time: built together, the plugin gets the features the app asks of shared crates, and
    # changes with them.
    foreach ($package in 'telemetry-plugin', 'cabpilot-desktop') {
        $cargoArguments = @('build', '--locked', '--target', $target, '-p', $package)
        if (-not $DebugBuild) { $cargoArguments += '--release' }
        Write-Host "==> cargo $($cargoArguments -join ' ')"
        # cargo reports progress on stderr; only its exit code says whether it failed.
        $ErrorActionPreference = 'Continue'
        & cargo @cargoArguments
        $ErrorActionPreference = 'Stop'
        if ($LASTEXITCODE -ne 0) { throw "cargo failed (exit code $LASTEXITCODE)" }
    }
} finally {
    [Environment]::SetEnvironmentVariable($flagsName, $flagsBefore)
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
    $source = Join-Path $root "target\$target\$profileDir\$name"
    if (-not (Test-Path $source)) { throw "Missing $source after the build" }
    Copy-Item $source (Join-Path $out $files[$name])
}

$licenses = Join-Path $out 'licenses'
New-Item -ItemType Directory -Force $licenses | Out-Null
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $out 'LICENSE.txt')
Copy-Item (Join-Path $root 'PLUGIN-EXCEPTION.txt') (Join-Path $out 'PLUGIN-EXCEPTION.txt')
& (Join-Path $PSScriptRoot 'write-notices.ps1') -OutFile (Join-Path $licenses 'third-party.txt')
# The standard library is not a crate of the tree; the toolchain ships its notices.
$library = Join-Path (& rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html'
if (-not (Test-Path $library)) { throw "Missing $library. Add it with: rustup component add rust-docs" }
Copy-Item $library (Join-Path $licenses 'rust-standard-library.html')

Write-Host ''
Get-ChildItem $out -File -Recurse | ForEach-Object { Write-Host ('{0}  ({1:N1} MiB)' -f $_.FullName, ($_.Length / 1MB)) }
