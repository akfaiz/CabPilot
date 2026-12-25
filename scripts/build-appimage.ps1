<#
.SYNOPSIS
  Builds the CabPilot AppImage for Linux (x86_64, Steam Deck) in a container and copies it to dist/.

.DESCRIPTION
  Writes dist\cabpilot-<version>-linux-x86_64.AppImage, and beside it the .zsync file with which an
  updater downloads only what changed. The AppImage holds the app, the plugin for the game (a Windows
  DLL, as the game runs under Proton), the few libraries a desktop may lack, and the licenses.
  It uses Docker (with BuildKit), or Podman where there is no docker command; the engine must be
  running. The steps are in packaging\linux\Dockerfile; its cargo caches make a second build much
  shorter.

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

$engine = @('docker', 'podman') | Where-Object { Get-Command $_ -CommandType Application -ErrorAction SilentlyContinue } |
    Select-Object -First 1
if (-not $engine) { throw 'The build needs Docker or Podman' }

function Invoke-Engine([string[]]$Arguments) {
    # The engines report progress on stderr; only the exit code says whether they failed.
    $ErrorActionPreference = 'Continue'
    & $engine @Arguments | Out-Host
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { throw "$engine $($Arguments[0]) failed (exit code $LASTEXITCODE)" }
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

# Docker finds Dockerfile.dockerignore and runs independent stages together by itself.
$options = if ($engine -eq 'podman') {
    @('--jobs', '2', '--ignorefile', (Join-Path $root 'packaging\linux\Dockerfile.dockerignore'))
} else {
    $env:DOCKER_BUILDKIT = '1'
    @()
}
Write-Host "==> $engine build ($stage, Rust $rust)"
Invoke-Engine (@('build') + $options + @(
    '--target', $stage, '--tag', $image,
    '--build-arg', "RUST_VERSION=$rust", '--build-arg', "VERSION=$version",
    '--file', (Join-Path $root 'packaging\linux\Dockerfile'), $root))
if ($Check) {
    Write-Host '==> the Linux checks passed'
    return
}

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$name = "cabpilot-$version-linux-x86_64.AppImage"
$container = (& $engine create $image) | Select-Object -Last 1
if ($LASTEXITCODE -ne 0) { throw "$engine create failed (exit code $LASTEXITCODE)" }
try {
    foreach ($file in $name, "$name.zsync") { Invoke-Engine @('cp', "${container}:/out/$file", (Join-Path $dist $file)) }
} finally {
    & $engine rm $container | Out-Null
}
Get-Item (Join-Path $dist $name), (Join-Path $dist "$name.zsync") | ForEach-Object { Write-Host ('{0}  ({1:N1} MiB)' -f $_.FullName, ($_.Length / 1MB)) }
