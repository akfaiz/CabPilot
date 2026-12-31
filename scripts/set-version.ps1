<#
.SYNOPSIS
  Sets the version of CabPilot in Cargo.toml and Cargo.lock.

.DESCRIPTION
  The version in Cargo.toml is that of the desktop app and the Android app alike; the crates of the
  plugin keep their own. The release workflow runs this with the version of the tag, in its own checkout only.

.PARAMETER Version
  MAJOR.MINOR.PATCH, or a version before it: 0.2.0-alpha.1, 0.2.0-beta.1 or 0.2.0-rc.1. The Android build
  makes its version code from it, which leaves room for 0 to 99 in the last two numbers and 1 to 29 after
  the word.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Version
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# The same rule is in apps\android\app\build.gradle.kts.
$number = '(0|[1-9]\d?)'
if ($Version -cnotmatch "\A(0|[1-9]\d{0,2})\.$number\.$number(-(alpha|beta|rc)\.([1-9]|1\d|2\d))?\z") {
    throw "'$Version' is not a version CabPilot can have. Use for example 0.2.0, or 0.2.0-beta.1 (alpha, beta or rc, 1 to 29)."
}

$manifest = Join-Path $root 'Cargo.toml'
$lock = Join-Path $root 'Cargo.lock'
$manifestText = [IO.File]::ReadAllText($manifest)
$lockText = [IO.File]::ReadAllText($lock)

$line = [regex]'(?m)^(version\s*=\s*")([^"]+)(")'
$found = $line.Match($manifestText)
if (-not $found.Success) { throw "No version in $manifest" }
$before = $found.Groups[2].Value
$manifestText = $line.Replace($manifestText, "`${1}$Version`${3}", 1)

# The crates of this repository are the ones without a source.
$own = [regex]('(?m)^(name = "[^"]+"\r?\nversion = ")' + [regex]::Escape($before) + '("\r?\n)(?!source = )')
$count = $own.Matches($lockText).Count
if ($count -eq 0) { throw "No crate of this repository has version $before in $lock" }
$lockText = $own.Replace($lockText, "`${1}$Version`${2}")

$utf8 = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText($manifest, $manifestText, $utf8)
[IO.File]::WriteAllText($lock, $lockText, $utf8)
Write-Host "==> version $before -> $Version ($count crates)"
