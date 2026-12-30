<#
.SYNOPSIS
  Measures map builds: time, processor, memory and the size of the files. Compares versions of the code.

.DESCRIPTION
  Builds map-build (release) from each -Ref and has each make the same map -Runs times, in turn, so that
  what else the PC does meets all of them alike. Then it shows a table for each game, with the difference to
  the first ref, and whether the files are the same to the byte.

  Without -Profile the map is that of the game and its DLC, without mods: the profile for it is made up. The
  game, its mods and the profiles are only read.

  Everything is written to target\bench: the programs, by commit, so that each is built once; the log of each
  run; and results.csv, to which every run is added. Delete the folder to start again.

  Close the game and other heavy programs first. The first run reads the game's files from the disk and later
  ones from memory, so with -Runs 1 the first ref looks slower than it is.

.PARAMETER Ref
  What to measure: commits, branches or tags, and "." for the files as they are now. The first is what the
  others are compared with.

.PARAMETER Game
  ets2, ats or both.

.PARAMETER Runs
  How often each ref makes each map.

.PARAMETER Profile
  Use this profile, with its mods: its name in the game, or the name of its folder.

.PARAMETER Without
  Parts to leave out of the map, with commas between: shading, water, elevation, buildings.

.PARAMETER GameDir
  The folder of the game, if Steam does not know it. For one game only.

.PARAMETER UserDir
  The game's folder in Documents, if it is elsewhere. For one game only.

.PARAMETER KeepMaps
  Keep the last map of each ref in target\bench\maps, to look at or compare.

.EXAMPLE
  .\scripts\bench-map-build.ps1
  Measures the code as it is now, with the map of ETS2.

.EXAMPLE
  .\scripts\bench-map-build.ps1 -Ref main, . -Game ets2, ats
  Compares the code as it is now with that of main, with both games.

.EXAMPLE
  .\scripts\bench-map-build.ps1 -Ref v0.2.0, HEAD -Profile "My profile" -Runs 5
#>
[CmdletBinding()]
param(
    [string[]]$Ref = @('.'),
    [string[]]$Game = @('ets2'),
    [ValidateRange(1, 100)][int]$Runs = 3,
    [string]$Profile,
    [string[]]$Without,
    [string]$GameDir,
    [string]$UserDir,
    [switch]$KeepMaps
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$bench = Join-Path $root 'target\bench'
$invariant = [Globalization.CultureInfo]::InvariantCulture

$games = @{
    ets2 = @{ Name = 'Euro Truck Simulator 2'; App = '227300'; Module = 'europe'; Process = 'eurotrucks2' }
    ats  = @{ Name = 'American Truck Simulator'; App = '270880'; Module = 'usa'; Process = 'amtrucks' }
}

# "powershell -File" gives "a,b" as one text.
$Ref = @($Ref | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$Game = @($Game | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim().ToLowerInvariant() } | Where-Object { $_ } | Select-Object -Unique)
$Without = @($Without | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
foreach ($key in $Game) {
    if (-not $games.ContainsKey($key)) { throw "Unknown game '$key': use ets2 or ats" }
}
if (-not $Ref -or -not $Game) { throw 'Name at least one ref and one game' }
if ($Game.Count -gt 1 -and ($GameDir -or $UserDir)) { throw '-GameDir and -UserDir are for one game' }

# Windows keeps the peaks of a process that has ended for as long as a handle to it is open.
if (-not ('CabPilotBench.Memory' -as [type])) {
    Add-Type -Namespace CabPilotBench -Name Memory -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)]
public struct Counters {
    public uint Size; public uint PageFaults;
    public UIntPtr PeakWorkingSet, WorkingSet, PeakPagedPool, PagedPool, PeakNonPagedPool, NonPagedPool, Pagefile, PeakPagefile;
}
[DllImport("kernel32.dll", SetLastError = true)]
static extern bool K32GetProcessMemoryInfo(IntPtr process, out Counters counters, uint size);
public static ulong[] Peaks(IntPtr process) {
    Counters counters;
    if (!K32GetProcessMemoryInfo(process, out counters, (uint)Marshal.SizeOf(typeof(Counters))))
        throw new System.ComponentModel.Win32Exception();
    return new ulong[] { counters.PeakWorkingSet.ToUInt64(), counters.PeakPagefile.ToUInt64() };
}
'@
}

# Runs a program that reports on stderr, where only the exit code says whether it failed.
function Invoke-Native([string]$What, [scriptblock]$Command) {
    $before = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $Command } finally { $ErrorActionPreference = $before }
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)" }
}

# The map-build of a ref: @{ Label; Commit; Exe }.
function Get-Builder([string]$Name) {
    $bin = Join-Path $bench 'bin'
    New-Item -ItemType Directory -Force $bin | Out-Null
    if ($Name -eq '.') {
        $commit = Invoke-Native 'git' { git -C $root rev-parse HEAD }
        $commit = $commit.Substring(0, 10)
        if (Invoke-Native 'git' { git -C $root status --porcelain }) { $commit += '+' }
        Write-Host '==> building map-build from the files as they are'
        Push-Location $root
        try { Invoke-Native 'cargo' { cargo build --quiet --release --locked --target-dir (Join-Path $root 'target') -p map-build } } finally { Pop-Location }
        # A copy, so that another build meanwhile does not change what is measured.
        $exe = Join-Path $bin 'map-build-now.exe'
        Copy-Item -Force (Join-Path $root 'target\release\map-build.exe') $exe
        return @{ Label = '.'; Commit = $commit; Exe = $exe }
    }

    $commit = Invoke-Native "git does not know '$Name', which" { git -C $root rev-parse --verify --quiet --end-of-options "$Name^{commit}" }
    $commit = $commit.Substring(0, 10)
    $exe = Join-Path $bin "map-build-$commit.exe"
    if (-not (Test-Path $exe)) {
        Write-Host "==> building map-build from $Name ($commit)"
        # A folder for each commit, what is built included: the files are as old as the commit, so in a folder
        # that is used again cargo would take the program of another commit for this one.
        $source = Join-Path $bench "src\$commit"
        if (Test-Path $source) { Remove-Item -Recurse -Force $source }
        New-Item -ItemType Directory -Force $source | Out-Null
        $archive = Join-Path $bench "src\$commit.tar"
        Invoke-Native 'git archive' { git -C $root archive --format=tar -o $archive $commit }
        Invoke-Native 'tar' { & "$env:SystemRoot\System32\tar.exe" -xf $archive -C $source }
        Remove-Item $archive
        $target = Join-Path $source 'target'
        Push-Location $source
        try { Invoke-Native 'cargo' { cargo build --quiet --release --locked --target-dir $target -p map-build } } finally { Pop-Location }
        Copy-Item (Join-Path $target 'release\map-build.exe') $exe
        Remove-Item -Recurse -Force $source
    }
    @{ Label = $Name; Commit = $commit; Exe = $exe }
}

function Get-SteamFolder {
    $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam' -ErrorAction SilentlyContinue).SteamPath
    if ($steam) { $steam.Replace('/', '\') }
}

function Find-Game($About) {
    $steam = Get-SteamFolder
    $libraries = @($steam)
    $list = if ($steam) { Join-Path $steam 'steamapps\libraryfolders.vdf' }
    if ($list -and (Test-Path $list)) {
        $libraries += Select-String -Path $list -Encoding UTF8 -Pattern '^\s*"path"\s+"(.+)"\s*$' |
            ForEach-Object { $_.Matches[0].Groups[1].Value.Replace('\\', '\') }
    }
    foreach ($library in $libraries | Where-Object { $_ }) {
        $folder = "$library\steamapps\common\$($About.Name)"
        if (Test-Path -LiteralPath (Join-Path $folder 'base.scs')) { return $folder }
    }
    throw "Steam has no $($About.Name) on this PC: name its folder with -GameDir"
}

# The id and the file of the profile to build with.
function Find-Profile($About, [string]$Key, [string]$Documents) {
    if (-not $Profile) {
        $file = Join-Path $bench "no-mods-$Key.sii"
        $text = "SiiNunit`n{`nuser_profile : _nameless.1 {`n map_path: `"/map/$($About.Module).mbd`"`n profile_name: `"Bench`"`n active_mods: 0`n}`n}`n"
        [IO.File]::WriteAllText($file, $text)
        return @{ Id = '42656E6368'; File = $file }
    }
    # A profile's folder is named by the hex of its name.
    $hex = -join ([Text.Encoding]::UTF8.GetBytes($Profile) | ForEach-Object { $_.ToString('X2') })
    $folders = @("$Documents\profiles", "$Documents\steam_profiles")
    $steam = Get-SteamFolder
    if ($steam) {
        $folders += Get-ChildItem -Directory "$steam\userdata" -ErrorAction SilentlyContinue |
            ForEach-Object { "$($_.FullName)\$($About.App)\remote\profiles" }
    }
    $found = foreach ($folder in $folders) {
        foreach ($id in $hex, $Profile) {
            $file = Join-Path $folder "$id\profile.sii"
            if (Test-Path -LiteralPath $file) { Get-Item -LiteralPath $file }
        }
    }
    $newest = $found | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $newest) { throw "$($About.Name) has no profile '$Profile'" }
    @{ Id = $newest.Directory.Name; File = $newest.FullName }
}

# One build: what it took and what came out.
function Measure-Build($Builder, [string[]]$Arguments, [string]$Out, [string]$Log) {
    # Start-Process puts the arguments together as they are.
    $line = ($Arguments | ForEach-Object { '"' + $_.TrimEnd('\') + '"' }) -join ' '
    $process = Start-Process -FilePath $Builder.Exe -ArgumentList $line -PassThru -NoNewWindow `
        -RedirectStandardOutput $Log -RedirectStandardError "$Log.err"
    try {
        # Without a look at the handle here there is neither an exit code nor a peak later.
        $handle = $process.Handle
        $process.WaitForExit()
    } finally {
        if (-not $process.HasExited) { $process.Kill() }
    }
    if ($process.ExitCode -ne 0) {
        throw "map-build of $($Builder.Label) failed: $(Get-Content "$Log.err" -Tail 3) ($Log)"
    }
    Remove-Item "$Log.err"
    $peaks = [CabPilotBench.Memory]::Peaks($handle)
    $files = @($Out, "$Out.cabroute") | Where-Object { Test-Path $_ }
    [pscustomobject]@{
        Seconds   = ($process.ExitTime - $process.StartTime).TotalSeconds
        Processor = $process.TotalProcessorTime.TotalSeconds
        Peak      = $peaks[0]
        Committed = $peaks[1]
        Package   = (Get-Item $Out).Length
        Graph     = if ($files.Count -gt 1) { (Get-Item $files[1]).Length } else { 0 }
        Hash      = ($files | ForEach-Object { (Get-FileHash $_ -Algorithm SHA256).Hash.Substring(0, 16) }) -join '-'
    }
}

function Format-Number([double]$Value, [string]$Format) { $Value.ToString($Format, $invariant) }

# A value, and how far it is from the first ref's.
function Format-Change([double]$Value, [double]$First, [string]$Format, [bool]$IsFirst) {
    $text = Format-Number $Value $Format
    if ($IsFirst -or $First -eq 0) { return $text }
    "$text ($(Format-Number (100 * ($Value - $First) / $First) '+0.0;-0.0;0.0')%)"
}

New-Item -ItemType Directory -Force $bench | Out-Null
$setups = foreach ($key in $Game) {
    $about = $games[$key]
    $documents = if ($UserDir) { $UserDir } else { Join-Path ([Environment]::GetFolderPath('MyDocuments')) $about.Name }
    $folder = if ($GameDir) { $GameDir } else { Find-Game $about }
    foreach ($needed in $folder, $documents) {
        if (-not (Test-Path -LiteralPath $needed)) { throw "There is no folder $needed" }
    }
    if (Get-Process $about.Process -ErrorAction SilentlyContinue) { Write-Warning "$($about.Name) is running, which slows the builds down" }
    $use = Find-Profile $about $key $documents
    $arguments = @('build', $folder, '--user-dir', $documents, '--profile', $use.Id, '--profile-file', $use.File,
        '--dir', "map/$($about.Module)", '--module', $about.Module)
    if ($Without) { $arguments += @('--without', ($Without -join ',')) }
    @{ Key = $key; Name = $about.Name; Arguments = $arguments }
}
$builders = @($Ref | Select-Object -Unique | ForEach-Object { Get-Builder $_ })

$maps = Join-Path $bench 'maps'
$logs = Join-Path $bench 'logs'
New-Item -ItemType Directory -Force $maps, $logs | Out-Null
$results = Join-Path $bench 'results.csv'
$started = Get-Date
$mods = if ($Profile) { 'profile' } else { 'none' }

foreach ($setup in $setups) {
    $taken = @{}
    for ($run = 1; $run -le $Runs; $run++) {
        for ($k = 0; $k -lt $builders.Count; $k++) {
            $builder = $builders[$k]
            $file = "$($setup.Key)-$($builder.Commit.TrimEnd('+'))$(if ($builder.Label -eq '.') { '-now' })"
            $out = Join-Path $maps "$file.pmtiles"
            $log = Join-Path $logs "$($started.ToString('yyyyMMdd-HHmmss', $invariant))-$file-$run.log"
            Write-Host -NoNewline "==> $($setup.Key), run $run of ${Runs}, $($builder.Label) ... "
            try {
                $one = Measure-Build $builder ($setup.Arguments + @('--out', $out)) $out $log
            } finally {
                if (-not $KeepMaps) { Remove-Item "$out*" -ErrorAction SilentlyContinue }
            }
            Write-Host "$(Format-Number $one.Seconds '0.0') s"
            $taken[$k] = @($taken[$k] | Where-Object { $_ }) + $one
            # The profile is not named: the file may be passed on.
            [pscustomobject]@{
                Date = $started.ToString('s', $invariant); Game = $setup.Key; Mods = $mods; Without = $Without -join ' '
                Ref = $builder.Label; Commit = $builder.Commit; Run = $run
                Seconds = Format-Number $one.Seconds '0.00'; ProcessorSeconds = Format-Number $one.Processor '0.00'
                PeakBytes = $one.Peak; CommittedBytes = $one.Committed
                PackageBytes = $one.Package; GraphBytes = $one.Graph; Files = $one.Hash
            } | Export-Csv -Path $results -Append -NoTypeInformation -Encoding UTF8
        }
    }

    $sums = for ($k = 0; $k -lt $builders.Count; $k++) {
        $all = @($taken[$k] | Sort-Object Seconds)
        $middle = ($all[[Math]::Floor(($all.Count - 1) / 2)].Seconds + $all[[Math]::Floor($all.Count / 2)].Seconds) / 2
        if (@($all.Hash | Select-Object -Unique).Count -gt 1) {
            Write-Warning "$($builders[$k].Label) did not make the same files each time, which it should"
        }
        [pscustomobject]@{
            Fastest = $all[0].Seconds; Median = $middle; Processor = $all[0].Processor
            Peak = ($all.Peak | Measure-Object -Maximum).Maximum / 1GB
            Committed = ($all.Committed | Measure-Object -Maximum).Maximum / 1GB
            # As in the documents: a million bytes.
            Package = $all[0].Package / 1e6; Graph = $all[0].Graph / 1e6; Hash = $all[0].Hash
        }
    }
    $sums = @($sums)
    $first = $sums[0]
    $table = for ($k = 0; $k -lt $builders.Count; $k++) {
        $sum = $sums[$k]
        $isFirst = $k -eq 0
        [pscustomobject][ordered]@{
            'Ref'           = $builders[$k].Label
            'Commit'        = $builders[$k].Commit
            'Fastest s'     = Format-Change $sum.Fastest $first.Fastest '0.0' $isFirst
            'Median s'      = Format-Change $sum.Median $first.Median '0.0' $isFirst
            'Processor s'   = Format-Change $sum.Processor $first.Processor '0' $isFirst
            'Peak RAM GiB'  = Format-Change $sum.Peak $first.Peak '0.00' $isFirst
            'Committed GiB' = Format-Change $sum.Committed $first.Committed '0.00' $isFirst
            'Package MB'    = Format-Change $sum.Package $first.Package '0.0' $isFirst
            'Graph MB'      = Format-Change $sum.Graph $first.Graph '0.0' $isFirst
            'Same files'    = if ($isFirst) { '' } elseif ($sum.Hash -eq $first.Hash) { 'yes' } else { 'no' }
        }
    }
    $title = "$($setup.Name), $(if ($Profile) { 'with the mods of the profile' } else { 'no mods' })"
    if ($Without) { $title += ", without $($Without -join ', ')" }
    Write-Host "`n$title, $Runs run(s) each"
    Write-Host (($table | Format-Table -AutoSize | Out-String -Width 250).TrimEnd() + "`n")
}
Write-Host "All runs are in $results"
