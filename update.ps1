<#
.SYNOPSIS
    Installs the latest FlowGet release from GitHub (use when the app says
    "A new version is available").
.DESCRIPTION
    Downloads the newest release zip with the GitHub CLI, extracts the new
    binaries over the installed ones, then re-registers the browser bridge.
    Your download list and settings are kept (they live in APPDATA\FlowGet).

    Usage:  powershell -ExecutionPolicy Bypass -File update.ps1
#>
$ErrorActionPreference = "Stop"
$AppDir = $PSScriptRoot
$TargetDir = Join-Path $env:LOCALAPPDATA "FlowGet"
$Temp = Join-Path $env:TEMP "flowget-update"

Write-Host "=== FlowGet update ===" -ForegroundColor Cyan

# 1. What is installed now?
$current = "0.0.0"
$versionFile = Join-Path $TargetDir "version.txt"
if (Test-Path $versionFile) { $current = (Get-Content $versionFile -Raw).Trim() }
Write-Host "Installed: $current" -ForegroundColor Gray

# 2. Download the newest release zip.
if (Test-Path $Temp) { Remove-Item $Temp -Recurse -Force }
New-Item -ItemType Directory -Path $Temp -Force | Out-Null
Write-Host "Downloading latest release..." -ForegroundColor Yellow
& gh release download --repo zougar99/flowget --pattern "*.zip" --dir $Temp --clobber 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Could not download the release (is gh logged in and the token valid?)" }
$zip = Get-ChildItem $Temp -Filter "*.zip" | Sort-Object Name -Descending | Select-Object -First 1
if (-not $zip) { throw "No zip found in the release." }
Write-Host "Downloaded: $($zip.Name)" -ForegroundColor Green

# 3. Extract and read the packaged version.
$extract = Join-Path $Temp "extract"
Expand-Archive -Path $zip.FullName -DestinationPath $extract -Force
$package = Get-ChildItem $extract -Directory | Where-Object { $_.Name -like "flowget-portable-*" } | Select-Object -First 1
if (-not $package) { throw "The zip has no flowget-portable folder." }
$newVersion = $package.Name -replace "flowget-portable-", ""
Write-Host "New version: $newVersion" -ForegroundColor Green

# 4. Stop the running app so the files can be replaced.
$running = Get-Process -Name flowget -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Closing the running app..." -ForegroundColor Yellow
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 800
}

# 5. Replace the binaries and re-run the installer (keeps state and token).
foreach ($exe in @("flowget.exe", "flowget-host.exe")) {
    $source = Join-Path $package.FullName $exe
    if (-not (Test-Path $source)) { throw "Missing $exe in the package." }
    Copy-Item $source (Join-Path $TargetDir $exe) -Force
}
& powershell -ExecutionPolicy Bypass -File (Join-Path $AppDir "install.ps1") -SkipBuild -NoToken
if ($LASTEXITCODE -ne 0) { throw "install.ps1 failed" }

Write-Host "`n=== Updated to $newVersion ===" -ForegroundColor Cyan
Write-Host "Your download list and settings were kept." -ForegroundColor Gray
Write-Host "Start the app from the desktop shortcut." -ForegroundColor Gray
