<#
.SYNOPSIS
  Writes the notes of a release: the section of its version in CHANGELOG.md.

.DESCRIPTION
  Stops if the changelog has no section for the version, or an empty one. Links to files of the repository
  are written out in full, to the file at the tag, as a relative link does not work on a release page.
  The last line links to all commits since the version before, which is the next section of the changelog.
  The first version has no such line.

.PARAMETER Version
  The version without the v of its tag, such as 0.1.0.

.PARAMETER OutFile
  The Markdown file to write.

.PARAMETER Changelog
  The changelog to read; the one of the repository by default.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$OutFile,
    [string]$Changelog
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Changelog) { $Changelog = Join-Path $root 'CHANGELOG.md' }

$notes = New-Object Collections.Generic.List[string]
$inside = $false
$seen = $false
$previous = $null
foreach ($line in [IO.File]::ReadAllLines((Resolve-Path $Changelog).ProviderPath)) {
    if ($line -match '^## ') {
        if ($seen -and -not $previous -and $line -match '^## \[?(\d[^\]\s]*)') { $previous = $Matches[1] }
        $inside = $line -match ('^## \[?' + [regex]::Escape($Version) + '\]?(\s|$)')
        if ($inside) { $seen = $true }
        continue
    }
    # The addresses of the version headings, at the end of the file.
    if ($line -match '^\[[^\]]+\]:\s') { continue }
    if ($inside) { $notes.Add($line) }
}
if (-not $seen) { throw "CHANGELOG.md has no section '## [$Version]'. Rename Unreleased to it before the tag." }
$text = ($notes -join "`n").Trim()
if (-not $text) { throw "The section of $Version in CHANGELOG.md is empty." }

$repository = 'https://github.com/akfaiz/CabPilot'
$files = "$repository/blob/v$Version/"
$text = [regex]::Replace($text, '\]\((?![a-zA-Z][a-zA-Z0-9+.-]*:|#|/)(?:\./)?', "]($files")
if ($previous) {
    $range = "v$previous...v$Version"
    $text += "`n`n**Full Changelog**: [$range]($repository/compare/$range)"
}

$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
[IO.File]::WriteAllText($path, "$text`n", (New-Object Text.UTF8Encoding $false))
Write-Host "==> notes of $Version`: $($text.Split("`n").Count) lines"
