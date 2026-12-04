<#
.SYNOPSIS
    Publishes a new FlowGet version: bump, build, package, push, GitHub release.
.DESCRIPTION
    One command does the whole update cycle. When it finishes, the app on every
    PC that has FlowGet installed sees "A new version is available" on startup
    (the private-repo token is written by install.ps1).

    Usage:
        powershell -ExecutionPolicy Bypass -File release.ps1 -Version 0.4.0
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Title = "",
    [string]$Notes = ""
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
# The extension is published at the same time as the app.
$manifestFiles = @(
    (Join-Path $AppDir "extension-v2\chrome\manifest.json"),
    (Join-Path $AppDir "extension-v2\firefox\manifest.json")
)
$extPattern = '"version": "\d+\.\d+\.\d+"'
foreach ($m in $manifestFiles) {
    $text = [System.IO.File]::ReadAllText($m)
    $extCurrent = [regex]::Match($text, $extPattern).Value
    if ($extCurrent) {
        [System.IO.File]::WriteAllText($m, $text.Replace($extCurrent, '"version": "' + $Version + '"'))
    }
}
Write-Host "Version bumped to $Version" -ForegroundColor Green

# 3. Build and package.
Write-Host "`nBuilding release..." -ForegroundColor Yellow
& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run --release --bin make-icons | Out-Null

$zip = Join-Path $AppDir "target\package\flowget-portable-$Version.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
& powershell -ExecutionPolicy Bypass -File (Join-Path $AppDir "package.ps1") -Version $Version -SkipBuild
if (-not (Test-Path $zip)) { throw "package was not created" }
Write-Host "Packaged: $zip" -ForegroundColor Green

# Build the single self-contained installer too.
& powershell -ExecutionPolicy Bypass -File (Join-Path $AppDir "build-setup.ps1")
$setupExe = Join-Path $AppDir "FlowGet-Setup.exe"
if (-not (Test-Path $setupExe)) { throw "FlowGet-Setup.exe was not created" }
Write-Host "Installer: $setupExe" -ForegroundColor Green

# 4. Commit, tag and push.
Write-Host "`nPushing to GitHub..." -ForegroundColor Yellow
git add -A
git commit -m "Release v$Version"
git push origin main
git tag "v$Version"
git push origin "v$Version"

# 5. Create the GitHub release with the zip attached.
if (-not $Title) { $Title = "FlowGet v$Version" }
if (-not $Notes) { $Notes = "FlowGet v$Version - download manager + browser companion." }
gh release create "v$Version" --title $Title --notes $Notes $zip $setupExe

Write-Host "`n=== Release v$Version published ===" -ForegroundColor Cyan
Write-Host "Installed FlowGet apps will now show the update banner." -ForegroundColor Gray
Write-Host "To update this PC: run install.ps1 (or extract the zip over the install folder)." -ForegroundColor Gray
