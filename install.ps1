<#
.SYNOPSIS
    Installs the FlowGet desktop app and registers the browser bridge.
.DESCRIPTION
    * builds the release binaries (flowget.exe + flowget-host.exe)
    * copies them to %LOCALAPPDATA%\FlowGet
    * writes the native messaging host manifests with the real paths
    * registers the host for Chrome, Edge and Firefox

    The extension ships with a fixed public key, so its ID never changes:
    the host manifest can list the exact origin Chrome requires.
#>

param(
    [switch]$Uninstall,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

# Configuration
$ProjectRoot = Split-Path $PSScriptRoot -Parent
$AppDir = Join-Path $ProjectRoot "app"
$ExtensionDir = Join-Path $ProjectRoot "app\extension"
$TargetDir = Join-Path $env:LOCALAPPDATA "FlowGet"
$HostName = "com.flowget.host"
$FirefoxAddonId = "flowget@flowget.app"

$ChromeManifest = Join-Path $TargetDir "flowget-host-manifest.json"
$FirefoxManifest = Join-Path $TargetDir "flowget-host-manifest-firefox.json"

Write-Host "=== FlowGet Installer ===" -ForegroundColor Cyan
Write-Host "Project: $ProjectRoot" -ForegroundColor Gray
Write-Host "Target:  $TargetDir" -ForegroundColor Gray

if ($Uninstall) {
    Write-Host "`nUninstalling FlowGet..." -ForegroundColor Yellow

    $regPaths = @(
        "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$HostName",
        "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\$HostName",
        "HKCU:\Software\Mozilla\NativeMessagingHosts\$HostName"
    )
    foreach ($regPath in $regPaths) {
        if (Test-Path $regPath) {
            Remove-Item $regPath -Force
            Write-Host "Removed: $regPath" -ForegroundColor Green
        }
    }

    $firefoxManifest = Join-Path $env:APPDATA "Mozilla\NativeMessagingHosts\$HostName.json"
    if (Test-Path $firefoxManifest) {
        Remove-Item $firefoxManifest -Force
        Write-Host "Removed Firefox manifest" -ForegroundColor Green
    }

    if (Test-Path $TargetDir) {
        Remove-Item $TargetDir -Recurse -Force
        Write-Host "Removed app directory: $TargetDir" -ForegroundColor Green
    }

    Write-Host "`nUninstall complete!" -ForegroundColor Cyan
    exit 0
}

# --- Extension id -----------------------------------------------------------
$extensionId = & (Join-Path $ExtensionDir "extension-id.ps1")
if (-not $extensionId) {
    throw "Could not compute the extension id from chrome\manifest.json"
}
Write-Host "Extension id: $extensionId" -ForegroundColor Cyan

# --- Build ------------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Host "`nBuilding release..." -ForegroundColor Yellow
    Push-Location $AppDir
    $buildResult = & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release 2>&1
    $exitCode = $LASTEXITCODE
    Pop-Location

    if ($exitCode -ne 0) {
        Write-Host "Build failed:" -ForegroundColor Red
        Write-Host $buildResult -ForegroundColor Red
        exit 1
    }
    Write-Host "Build successful!" -ForegroundColor Green

    # The mark of the app and the icons of the extension.
    Write-Host "Drawing the icons..." -ForegroundColor Yellow
    Push-Location $AppDir
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" run --release --bin make-icons 2>&1 | Out-Null
    Pop-Location
}

# --- Install the binaries ---------------------------------------------------
if (-not (Test-Path $TargetDir)) {
    New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
}

foreach ($exe in @("flowget.exe", "flowget-host.exe")) {
    $source = Join-Path $AppDir "target\release\$exe"
    if (-not (Test-Path $source)) {
        Write-Host "Error: $exe not found at $source" -ForegroundColor Red
        exit 1
    }
    Copy-Item $source (Join-Path $TargetDir $exe) -Force
    Write-Host "Installed: $(Join-Path $TargetDir $exe)" -ForegroundColor Green
}

$hostExe = Join-Path $TargetDir "flowget-host.exe"

# --- Native messaging host manifests ---------------------------------------
Write-Host "`nWriting native messaging manifests..." -ForegroundColor Yellow

# Chrome / Edge: the origin must be the exact extension id (no wildcards).
$chrome = [ordered]@{
    name         = $HostName
    description  = "FlowGet native messaging host for browser integration."
    path         = $hostExe
    type         = "stdio"
    allowed_origins = @("chrome-extension://$extensionId/")
}
$chrome | ConvertTo-Json -Depth 5 | Out-File -FilePath $ChromeManifest -Encoding utf8
Write-Host "Generated: $ChromeManifest" -ForegroundColor Green

# Firefox: the add-on id from browser_specific_settings.gecko.id.
$firefox = [ordered]@{
    name         = $HostName
    description  = "FlowGet native messaging host for browser integration."
    path         = $hostExe
    type         = "stdio"
    allowed_extensions = @($FirefoxAddonId)
}
$firefox | ConvertTo-Json -Depth 5 | Out-File -FilePath $FirefoxManifest -Encoding utf8
Write-Host "Generated: $FirefoxManifest" -ForegroundColor Green

# Keep a copy inside the project so the repository always shows the real files.
$chromeProject = Join-Path $ExtensionDir "chrome\flowget-host-manifest.json"
$firefoxProject = Join-Path $ExtensionDir "firefox\flowget-host-manifest.json"
Copy-Item $ChromeManifest $chromeProject -Force
Copy-Item $FirefoxManifest $firefoxProject -Force
Write-Host "Updated the project copies of the manifests" -ForegroundColor Green

# --- Registry ---------------------------------------------------------------
Write-Host "`nRegistering the native messaging host..." -ForegroundColor Yellow

$registrations = @(
    @{ Key = "HKCU:\Software\Google\Chrome\NativeMessagingHosts\$HostName"; Manifest = $ChromeManifest },
    @{ Key = "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\$HostName"; Manifest = $ChromeManifest },
    @{ Key = "HKCU:\Software\Mozilla\NativeMessagingHosts\$HostName"; Manifest = $FirefoxManifest }
)

foreach ($reg in $registrations) {
    $key = $reg.Key
    if (-not (Test-Path $key)) {
        New-Item -Path $key -Force | Out-Null
    }
    New-ItemProperty -Path $key -Name "(Default)" -Value $reg.Manifest -PropertyType String -Force | Out-Null
    Write-Host "Registered: $key" -ForegroundColor Green
}

# Firefox also reads the manifest from its own folder.
$firefoxDir = Join-Path $env:APPDATA "Mozilla\NativeMessagingHosts"
if (-not (Test-Path $firefoxDir)) {
    New-Item -ItemType Directory -Path $firefoxDir -Force | Out-Null
}
Copy-Item $FirefoxManifest (Join-Path $firefoxDir "$HostName.json") -Force
Write-Host "Registered Firefox manifest: $firefoxDir\$HostName.json" -ForegroundColor Green

# --- Next steps -------------------------------------------------------------
Write-Host "`n=== Installation complete! ===" -ForegroundColor Cyan
Write-Host ""
Write-Host "1. CHROME / EDGE" -ForegroundColor Cyan
Write-Host "   chrome://extensions/ -> Developer mode -> Load unpacked" -ForegroundColor Gray
Write-Host "   Folder : $ExtensionDir\chrome" -ForegroundColor Gray
Write-Host "   The id must be: $extensionId" -ForegroundColor Gray
Write-Host ""
Write-Host "2. FIREFOX" -ForegroundColor Cyan
Write-Host "   about:debugging -> This Firefox -> Load Temporary Add-on" -ForegroundColor Gray
Write-Host "   File   : $ExtensionDir\firefox\manifest.json" -ForegroundColor Gray
Write-Host ""
Write-Host "3. START THE APP" -ForegroundColor Cyan
Write-Host "   $(Join-Path $TargetDir 'flowget.exe')" -ForegroundColor Gray
Write-Host "   The extension needs the app to be running (it also queues downloads" -ForegroundColor Gray
Write-Host "   when it is closed, and starts them on the next launch)." -ForegroundColor Gray
Write-Host ""
Write-Host "4. TEST THE BRIDGE" -ForegroundColor Cyan
Write-Host "   powershell -File `"$PSScriptRoot\test-bridge.ps1`" -Action ping" -ForegroundColor Gray
