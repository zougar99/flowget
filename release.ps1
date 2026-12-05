<#
.SYNOPSIS
    Starts a release of FlowGet: bump the numbers, commit, tag, push.
.DESCRIPTION
    The build and the publish are CI's job now (`.github/workflows/release.yml`):
    the tag starts it, the workflow builds the portable zip and FlowGet-Setup.exe
    on a clean Windows machine and creates the release with the notes read from
    the commits. This script is the half a person has to do on their own
    machine: the three files that carry the version, and the tag.

    Why the split: a build made on the machine of whoever tags is a build
    nobody can check. The tag is the source, the runner is the kitchen.

    Usage:
        powershell -ExecutionPolicy Bypass -File release.ps1 -Version 0.5.0
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Version
)

$ErrorActionPreference = "Stop"
$AppDir = $PSScriptRoot
Set-Location $AppDir

function Replace-InFile($path, $from, $to) {
    $text = [System.IO.File]::ReadAllText($path)
    if (-not $text.Contains($from)) { throw "Could not find '$from' in $path" }
    [System.IO.File]::WriteAllText($path, $text.Replace($from, $to))
}

Write-Host "=== FlowGet release $Version ===" -ForegroundColor Cyan

# 1. Read the current version before changing it.
$current = (Select-String -Path (Join-Path $AppDir "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
Write-Host "Current version: $current" -ForegroundColor Gray

# 2. Bump the version everywhere it is written.
Replace-InFile (Join-Path $AppDir "Cargo.toml") "version = `"$current`"" "version = `"$Version`""
Replace-InFile (Join-Path $AppDir "package.ps1") "`$Version = `"$current`"" "`$Version = `"$Version`""
# The README badge is a version too, and a stale one is seen by everyone.
$badge = "badge/version-$current-"
if ([System.IO.File]::ReadAllText((Join-Path $AppDir "README.md")).Contains($badge)) {
    Replace-InFile (Join-Path $AppDir "README.md") $badge "badge/version-$Version-"
}
# The browser extension has its own version (2.0.0) and its own life: it is
# not shipped through a store, so nothing reads that number to decide an
# update. Rewriting it to the app version here was a downgrade (2.0.0 ->
# 0.5.0), which Chrome and Firefox refuse to install over an older copy.
# Bump `extension-v2/*/manifest.json` by hand when the extension changes.
# The app carries the notes of the version it installs (`src/whats_new.rs`),
# and a release with no entry fails its own test. The text is a person's job;
# this only checks that the entry exists before the tag is pushed.
$notes = Join-Path $AppDir "src\whats_new.rs"
if (-not (Select-String -Path $notes -Pattern "version:\s*`"$Version`"" -Quiet)) {
    throw "src/whats_new.rs has no notes for $Version: add a Release { version: `"$Version`", notes: &[...] } first"
}
Write-Host "Version bumped to $Version" -ForegroundColor Green

# 3. The lock file carries the version too: the bump has to reach it or the
# next build rewrites it and the tag would not be the source.
$lock = Join-Path $AppDir "Cargo.lock"
$lockText = [System.IO.File]::ReadAllText($lock)
$lockText = [regex]::Replace($lockText, '(?m)^(name = "flowget"\r?\nversion = ")[^"]+(")', '${1}' + $Version + '${2}')
[System.IO.File]::WriteAllText($lock, $lockText)

# 4. Commit and tag. The push of the tag is what starts the build.
Write-Host "`nCommitting..." -ForegroundColor Yellow
git add Cargo.toml Cargo.lock package.ps1 README.md src/whats_new.rs
git commit -m "Release v$Version"
git tag "v$Version"
git push origin main
git push origin "v$Version"

Write-Host "`n=== v$Version tagged and pushed ===" -ForegroundColor Cyan
Write-Host "The Release workflow is building it; the page will appear in a few minutes:"
Write-Host "  https://github.com/zougar99/flowget/releases" -ForegroundColor Gray
Write-Host "The notes are the commit titles since the previous tag; the two files are"
Write-Host "flowget-portable-$Version.zip and FlowGet-Setup.exe."
