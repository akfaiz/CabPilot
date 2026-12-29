<#
.SYNOPSIS
  Writes the license notices of everything inside the desktop app and the plugin.

.DESCRIPTION
  Lists the crates that are linked into the app and cabpilot_telemetry.dll (cargo tree, without build
  tools and procedural macros) and writes one text file with the license files each crate ships. The few
  crates that ship none take their text from docs\licenses\texts, where upstream's was copied to. A crate with
  neither stops the script, so a new dependency cannot be released without its notice.

.PARAMETER OutFile
  The text file to write.

.PARAMETER Target
  The system the app is built for: windows (the default) or linux. The plugin is a Windows DLL for both.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutFile,
    [ValidateSet('windows', 'linux')][string]$Target = 'windows'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$texts = Join-Path $root 'docs\licenses\texts'
$linux = $Target -eq 'linux'
$app = if ($linux) { 'cabpilot' } else { 'cabpilot.exe' }
$appTarget = if ($linux) { 'x86_64-unknown-linux-gnu' } else { 'x86_64-pc-windows-msvc' }
$pluginTarget = if ($linux) { 'x86_64-pc-windows-gnu' } else { 'x86_64-pc-windows-msvc' }

# Crates whose package holds no license file, and the file in docs\licenses\texts that has it.
$withoutFile = @{
    'accesskit' = 'accesskit.txt'; 'accesskit_consumer' = 'accesskit.txt'; 'accesskit_windows' = 'accesskit.txt'
    'bcdec_rs' = 'bcdec_rs.txt'; 'gdeflate-sys' = 'gdeflate-sys.txt'; 'gpui-kit' = 'gpui-kit.txt'
    'lyon_geom' = 'lyon.txt'; 'lyon_path' = 'lyon.txt'; 'mac' = 'apache-2.0.txt'; 'profiling' = 'profiling.txt'
    'accesskit_atspi_common' = 'accesskit.txt'; 'accesskit_unix' = 'accesskit.txt'; 'harfrust' = 'harfrust.txt'
    'pathfinder_geometry' = 'pathfinder.txt'; 'pathfinder_simd' = 'pathfinder.txt'; 'spirv' = 'apache-2.0.txt'
    'zed-xim-ctext' = 'xim-rs.txt'; 'zed-xim-parser' = 'xim-rs.txt'
    'rust-i18n-support' = 'rust-i18n.txt'; 'seahash' = 'seahash.txt'; 'svg_fmt' = 'svg_fmt.txt'; 'taffy' = 'taffy.txt'
    'alloc-stdlib' = 'alloc-stdlib.txt'; 'geo-traits' = 'geo.txt'; 'i_key_sort' = 'i_key_sort.txt'
    'i_overlay' = 'i_overlay.txt'; 'usize_cast' = 'apache-2.0.txt'; 'wuff' = 'wuff.txt'
}
# What is in the programs and is not a crate of its own.
$others = @(
    @{ Name = 'SCS Telemetry SDK'; License = 'MIT'; File = 'crates\scs-sdk-sys\SDK_LICENSE.txt' }
    @{ Name = 'CityHash 1.0.3 (Google)'; License = 'MIT'; File = 'docs\licenses\texts\cityhash.txt' }
    @{ Name = 'Lucide icons'; License = 'ISC AND MIT'; File = 'apps\desktop\assets\ui\LICENSE-LUCIDE' }
    @{ Name = 'Noto Sans (glyphs of the map preview)'; License = 'OFL-1.1'; File = 'apps\android\app\src\main\assets\glyphs\LICENSE-NotoSans-OFL.txt' }
)
if ($linux) {
    $others += @{ Name = 'AppImage type 2 runtime 20251108'; License = 'MIT, with musl, libfuse (LGPL-2.1), squashfuse, zstd, zlib and mimalloc'; File = 'docs\licenses\texts\appimage-runtime.txt' }
}

function Read-Text([string]$Path) {
    ([IO.File]::ReadAllText($Path) -replace "`r`n?", "`n").Trim()
}

Push-Location $root
try {
    # cargo writes progress to stderr; only its exit code says whether it failed.
    $ErrorActionPreference = 'Continue'
    $tree = foreach ($part in @(@('cabpilot-desktop', $appTarget), @('telemetry-plugin', $pluginTarget))) {
        # The crates of another system are not here until they are asked for.
        & cargo fetch --locked --target $part[1]
        if ($LASTEXITCODE -ne 0) { throw "cargo fetch failed (exit code $LASTEXITCODE)" }
        & cargo tree --locked -p $part[0] -e 'normal,no-proc-macro' --target $part[1] --prefix none -f '{p}|{l}|{r}'
        if ($LASTEXITCODE -ne 0) { throw "cargo tree failed (exit code $LASTEXITCODE)" }
    }
    $ErrorActionPreference = 'Stop'
} finally {
    Pop-Location
}

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$sources = @(Get-ChildItem (Join-Path $cargoHome 'registry\src') -Directory)

$components = New-Object Collections.Generic.List[string]
$byText = [ordered]@{}
function Add-Notice([string]$Component, [string]$Text) {
    $key = $Text -replace '\s+', ' '
    if (-not $byText.Contains($key)) { $byText[$key] = @{ Text = $Text; Used = New-Object Collections.Generic.List[string] } }
    if (-not $byText[$key].Used.Contains($Component)) { $byText[$key].Used.Add($Component) }
}

foreach ($other in $others) {
    $components.Add("$($other.Name)  [$($other.License)]")
    Add-Notice $other.Name (Read-Text (Join-Path $root $other.File))
}

$missing = @()
$crates = $tree | ForEach-Object { $_ -replace ' \(\*\)$', '' } | Where-Object { $_ } | Sort-Object -Unique
foreach ($line in $crates) {
    $package, $license, $repository = $line -split '\|', 3
    if ($package -notmatch '^(\S+) v(\S+)( \((.+)\))?$') { throw "Unexpected line from cargo tree: $line" }
    if ($Matches[4]) { continue } # a crate of this repository
    $name = $Matches[1]
    $version = $Matches[2]
    $component = "$name $version"
    $components.Add("$component  [$license]  $repository")

    $folder = $sources | ForEach-Object { Join-Path $_.FullName "$name-$version" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $folder) { throw "The source of $component is not in $cargoHome; run 'cargo fetch'" }
    $found = @(Get-ChildItem $folder | Where-Object { $_.Name -match '^(licen[sc]e|copying|copyright|notice|unlicense)' } |
        ForEach-Object { if ($_.PSIsContainer) { Get-ChildItem $_.FullName -File -Recurse } else { $_ } } | ForEach-Object { $_.FullName })
    if ($found.Count -eq 0 -and $withoutFile.ContainsKey($name)) { $found = @(Join-Path $texts $withoutFile[$name]) }
    if ($found.Count -eq 0) { $missing += "$component ($license)"; continue }
    foreach ($file in $found) { Add-Notice $component (Read-Text $file) }
}
if ($missing) {
    throw "No license text for: $($missing -join ', '). Add upstream's file to docs\licenses\texts and name it in scripts\write-notices.ps1."
}

$line = '=' * 78
$out = New-Object Text.StringBuilder
[void]$out.AppendLine("CabPilot is free software under the GNU General Public License v3.0 or later (see LICENSE.txt).")
[void]$out.AppendLine("Its source code is at https://github.com/akfaiz/CabPilot").AppendLine()
[void]$out.AppendLine("$app and cabpilot_telemetry.dll contain the software below, each under its own license.")
[void]$out.AppendLine("The notices of the Rust standard library are in rust-standard-library.html.").AppendLine()
foreach ($component in $components) { [void]$out.AppendLine("  $component") }
foreach ($notice in $byText.Values) {
    [void]$out.AppendLine().AppendLine($line).AppendLine("For: $($notice.Used -join ', ')").AppendLine($line).AppendLine()
    [void]$out.AppendLine($notice.Text)
}
$text = $out.ToString() -replace "`r`n?", "`n" -replace "`n", "`r`n"
[IO.File]::WriteAllText($OutFile, $text, (New-Object Text.UTF8Encoding $false))
Write-Host ("==> notices: {0} components, {1} texts" -f $components.Count, $byText.Count)
