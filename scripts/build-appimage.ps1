<#
.SYNOPSIS
  Builds the CabPilot AppImage for Linux (x86_64, Steam Deck) in a container and copies it to dist/.

.DESCRIPTION
  Writes dist\CabPilot-<version>-x86_64.AppImage. It holds the app, the plugin for the game (a Windows
  DLL, as the game runs under Proton), the few libraries a desktop may lack, and the licenses. The container
  engine must be running. The steps are in packaging\linux\Dockerfile; its cargo caches make a second build
  much shorter.

.PARAMETER Check
  Run clippy and the tests on Linux, and the plugin's tests under Wine, instead of building.
#>
[CmdletBinding()]
param(
    [switch]$Check
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
$version = $versionLine.Matches[0].Groups[1].Value
# The same compiler as here, so the notices of the standard library are the right ones.
if ((& rustc --version) -notmatch '^rustc (\d+\.\d+\.\d+) ') { throw 'The build needs a stable Rust toolchain' }
$rust = $Matches[1]

function Invoke-Podman([string[]]$Arguments) {
    # podman reports progress on stderr; only its exit code says whether it failed.
    $ErrorActionPreference = 'Continue'
    & podman @Arguments | Out-Host
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw "podman $($Arguments[0]) failed (exit code $LASTEXITCODE)" }
}

$stage = if ($Check) { 'check' } else { 'appimage' }
$image = "localhost/cabpilot-$stage"
if (-not $Check) {
    $licenses = Join-Path $root 'target\appimage-licenses'
    if (Test-Path $licenses) { Remove-Item -Recurse -Force $licenses }
    New-Item -ItemType Directory -Force $licenses | Out-Null
    & (Join-Path $PSScriptRoot 'write-notices.ps1') -Target linux -OutFile (Join-Path $licenses 'third-party.txt')
    $library = Join-Path (& rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html'
    if (-not (Test-Path $library)) { throw "Missing $library. Add it with: rustup component add rust-docs" }
    Copy-Item $library (Join-Path $licenses 'rust-standard-library.html')
}

Write-Host "==> podman build ($stage, Rust $rust)"
Invoke-Podman @(
    'build', '--jobs', '2', '--target', $stage, '--tag', $image,
    '--build-arg', "RUST_VERSION=$rust", '--build-arg', "VERSION=$version",
    '--file', (Join-Path $root 'packaging\linux\Dockerfile'),
    '--ignorefile', (Join-Path $root 'packaging\linux\Dockerfile.dockerignore'), $root)
if ($Check) {
    Write-Host '==> the Linux checks passed'
    return
}

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$name = "CabPilot-$version-x86_64.AppImage"
$container = (& podman create $image) | Select-Object -Last 1
if ($LASTEXITCODE -ne 0) { throw "podman create failed (exit code $LASTEXITCODE)" }
try {
    Invoke-Podman @('cp', "${container}:/out/$name", (Join-Path $dist $name))
} finally {
    & podman rm $container | Out-Null
}
Get-Item (Join-Path $dist $name) | ForEach-Object { Write-Host ('{0}  ({1:N1} MiB)' -f $_.FullName, ($_.Length / 1MB)) }
