<#
.SYNOPSIS
  Builds the Windows installer of the desktop app with NSIS.

.DESCRIPTION
  Runs build-desktop.ps1, then packs dist\cabpilot-desktop into dist\cabpilot-<version>-windows-x86_64-setup.exe with
  packaging\windows\cabpilot.nsi. Needs NSIS 3 (makensis on the PATH or in its usual folder). The installer is not
  signed.

.PARAMETER SkipBuild
  Pack what is in dist\cabpilot-desktop already, without building it again.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# Looked for first: a build takes minutes.
$makensis = Get-Command makensis -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
if (-not $makensis) {
    $makensis = @(${env:ProgramFiles(x86)}, $env:ProgramFiles) | Where-Object { $_ } |
        ForEach-Object { Join-Path $_ 'NSIS\makensis.exe' } | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $makensis) { throw 'makensis was not found. Install NSIS 3: winget install NSIS.NSIS' }

if (-not $SkipBuild) { & (Join-Path $PSScriptRoot 'build-desktop.ps1') }

$versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
$version = $versionLine.Matches[0].Groups[1].Value
$source = Join-Path $root 'dist\cabpilot-desktop'
if (-not (Test-Path (Join-Path $source "cabpilot-$version.exe"))) {
    throw "No release build of $version in $source. Run this again without -SkipBuild."
}

$output = Join-Path $root "dist\cabpilot-$version-windows-x86_64-setup.exe"
$nsisArguments = @(
    '/V2', '/WX', '/INPUTCHARSET', 'UTF8',
    "/DVERSION=$version", "/DVERSION_NUMBERS=$($version -replace '-.*$')", "/DSOURCE=$source", "/DASSETS=$(Join-Path $root 'apps\desktop\assets')", "/DOUTPUT=$output",
    (Join-Path $root 'packaging\windows\cabpilot.nsi')
)
Write-Host '==> makensis'
& $makensis @nsisArguments
if ($LASTEXITCODE -ne 0) { throw "makensis failed (exit code $LASTEXITCODE)" }

$hash = (Get-FileHash $output -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ''
Write-Host ('{0}  ({1:N1} MiB)' -f $output, ((Get-Item $output).Length / 1MB))
Write-Host "SHA-256  $hash"
