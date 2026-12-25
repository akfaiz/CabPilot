<#
.SYNOPSIS
  Builds the CabPilot Android APK and copies it to dist/.

.PARAMETER Target
  Which CPU architecture the APK is for.
    universal    one APK that runs on every device (the largest)
    arm64-v8a    nearly every phone and tablet made since 2017 (the smallest useful one)
    armeabi-v7a  older 32-bit ARM devices
    x86_64, x86  emulators on a PC
    all          one APK per architecture above, but not universal

.PARAMETER Variant
  debug (default: installable as is) or release (R8 optimized; needs a keystore to be installable, see NOTES).

.NOTES
  A debug APK is signed with the debug key, so it installs directly. A release APK is signed only when these environment variables are set; otherwise it is built unsigned,
  and Android refuses to install it.
    CABPILOT_KEYSTORE, CABPILOT_KEYSTORE_PASSWORD, CABPILOT_KEY_ALIAS, CABPILOT_KEY_PASSWORD

.EXAMPLE
  scripts\build-android.ps1 -Target arm64-v8a
  scripts\build-android.ps1 -Target universal -Variant release
#>
[CmdletBinding()]
param(
    [ValidateSet('universal', 'arm64-v8a', 'armeabi-v7a', 'x86_64', 'x86', 'all')]
    [string]$Target = 'universal',

    [ValidateSet('release', 'debug')]
    [string]$Variant = 'debug'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$android = Join-Path $root 'apps\android'
$dist = Join-Path $root 'dist'

# Gradle needs a JDK 17 or newer; Android Studio carries one.
if (-not $env:JAVA_HOME) {
    $studioJdk = 'C:\Program Files\Android\Android Studio\jbr'
    if (Test-Path $studioJdk) { $env:JAVA_HOME = $studioJdk }
}

# The Gradle build reads its version there too.
$versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
$versionName = $versionLine.Matches[0].Groups[1].Value
$signed = $Variant -eq 'debug' -or [bool]$env:CABPILOT_KEYSTORE
if ($Variant -eq 'release' -and $env:CABPILOT_KEYSTORE -and -not (Test-Path $env:CABPILOT_KEYSTORE)) {
    throw "CABPILOT_KEYSTORE points to a file that does not exist: $env:CABPILOT_KEYSTORE"
}

$abis = if ($Target -eq 'all') { @('arm64-v8a', 'armeabi-v7a', 'x86_64', 'x86') } else { @($Target) }
$task = if ($Variant -eq 'release') { ':app:assembleRelease' } else { ':app:assembleDebug' }
$outputs = Join-Path $android "app\build\outputs\apk\$Variant"
New-Item -ItemType Directory -Force $dist | Out-Null

$built = @()
Push-Location $android
try {
    foreach ($abi in $abis) {
        # Only this build's APK may be in the output folder when it is collected.
        if (Test-Path $outputs) { Remove-Item -Recurse -Force $outputs }
        $arguments = @($task)
        if ($abi -ne 'universal') { $arguments += "-Pcabpilot.abi=$abi" }
        Write-Host "==> $Variant APK for $abi"
        # Gradle may write to stderr; only its exit code says whether it failed.
        $ErrorActionPreference = 'Continue'
        if ($IsLinux) { & sh ./gradlew @arguments } else { & .\gradlew.bat @arguments }
        $ErrorActionPreference = 'Stop'
        if ($LASTEXITCODE -ne 0) { throw "Gradle failed for $abi (exit code $LASTEXITCODE)" }

        $apk = Get-ChildItem $outputs -Filter '*.apk' | Select-Object -First 1
        if (-not $apk) { throw "Gradle finished but left no APK in $outputs" }
        $suffix = if ($Variant -eq 'debug') { '-debug' } elseif ($signed) { '' } else { '-unsigned' }
        $destination = Join-Path $dist "cabpilot-$versionName-android-$abi$suffix.apk"
        Copy-Item $apk.FullName $destination -Force
        $built += Get-Item $destination
    }
} finally {
    Pop-Location
}

Write-Host ''
foreach ($file in $built) {
    Write-Host ('{0}  ({1:N1} MiB)' -f $file.FullName, ($file.Length / 1MB))
}
if (-not $signed) {
    Write-Warning 'Built unsigned: Android will not install it. Set CABPILOT_KEYSTORE, CABPILOT_KEYSTORE_PASSWORD, CABPILOT_KEY_ALIAS and CABPILOT_KEY_PASSWORD to sign, or use the default -Variant debug.'
}
