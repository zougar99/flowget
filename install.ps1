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
    [switch]$SkipBuild,
    [switch]$NoToken
)

$ErrorActionPreference = "Stop"

# Configuration  the repository root IS the app folder (Cargo.toml lives here).
$AppDir = $PSScriptRoot
$ExtensionDir = Join-Path $AppDir "extension-v2"
$TargetDir = Join-Path $env:LOCALAPPDATA "FlowGet"
$DataDir = Join-Path $env:APPDATA "FlowGet"
$HostName = "com.flowget.host"
$FirefoxAddonId = "flowget@flowget.app"

$ChromeManifest = Join-Path $TargetDir "flowget-host-manifest.json"
$FirefoxManifest = Join-Path $TargetDir "flowget-host-manifest-firefox.json"

Write-Host "=== FlowGet Installer ===" -ForegroundColor Cyan
Write-Host "Source: $AppDir" -ForegroundColor Gray
Write-Host "Target: $TargetDir" -ForegroundColor Gray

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

    # Shortcuts and the update token (state.json is kept: the user's list matters).
    foreach ($lnk in @(
        (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\FlowGet.lnk"),
        (Join-Path $env:USERPROFILE "Desktop\FlowGet.lnk")
    )) {
        if (Test-Path $lnk) { Remove-Item $lnk -Force }
    }
    $tokenFile = Join-Path $DataDir "update-token.txt"
    if (Test-Path $tokenFile) { Remove-Item $tokenFile -Force }
    Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
        -Name "FlowGet" -ErrorAction SilentlyContinue

    Write-Host "`nUninstall complete! (your download list was kept)" -ForegroundColor Cyan
    exit 0
}

# --- Extension id -----------------------------------------------------------
# The id is pinned by the public `key` of extension-v2/chrome/manifest.json, so
# it never changes and the browser registration below stays valid. Paste a
# different id here only when a different key is used.
$extensionId = "lipnnafdccpiiccngcfnmcadeapcolah"
Write-Host "Extension id: $extensionId" -ForegroundColor Cyan

# --- Build ------------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Host "`nBuilding release..." -ForegroundColor Yellow
    Push-Location $AppDir
    # Native tools write progress to stderr; with ErrorActionPreference=Stop
    # PowerShell turns that into an error. Temporarily relax it and rely on
    # the real exit code instead.
    $oldPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
    $exitCode = $LASTEXITCODE
    $ErrorActionPreference = $oldPref
    Pop-Location

    if ($exitCode -ne 0) {
        Write-Host "Build failed (exit $exitCode)." -ForegroundColor Red
        exit 1
    }
    Write-Host "Build successful!" -ForegroundColor Green

    # The mark of the app and the icons of the extension.
    Write-Host "Drawing the icons..." -ForegroundColor Yellow
    Push-Location $AppDir
    $oldPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" run --release --bin make-icons | Out-Null
    $ErrorActionPreference = $oldPref
    Pop-Location
}

# --- Install the binaries ---------------------------------------------------
# The app or the browser host may be running and holding the exe files: stop
# them first so the new binaries can be copied over.
Get-Process -Name flowget, flowget-host -ErrorAction SilentlyContinue |
    Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 700

if (-not (Test-Path $TargetDir)) {
    New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
}

foreach ($exe in @("flowget.exe", "flowget-host.exe")) {
    $source = Join-Path $AppDir "target\release\$exe"
    if (-not (Test-Path $source)) {
        Write-Host "Error: $exe not found at $source" -ForegroundColor Red
        exit 1
    }
    # The browser can respawn the native host while we copy. Kill it and
    # retry a few times before giving up.
    $copied = $false
    for ($attempt = 1; $attempt -le 8; $attempt++) {
        Get-Process -Name flowget, flowget-host -ErrorAction SilentlyContinue |
            Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 300
        try {
            Copy-Item $source (Join-Path $TargetDir $exe) -Force -ErrorAction Stop
            $copied = $true
            break
        } catch {
            if ($attempt -eq 8) {
                Write-Host "Error: could not replace $exe (it is locked)." -ForegroundColor Red
                exit 1
            }
        }
    }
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

# --- Start with Windows (the app stays available in the background) ---------
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
if (-not (Test-Path $runKey)) { New-Item -Path $runKey -Force | Out-Null }
New-ItemProperty -Path $runKey -Name "FlowGet" `
    -Value "$(Join-Path $TargetDir 'flowget.exe') --minimized" `
    -PropertyType String -Force | Out-Null
Write-Host "Start with Windows enabled (tray only)." -ForegroundColor Green

# --- Update token (private GitHub repo) -------------------------------------
# The app checks GitHub for new releases. A private repo needs a token; get it
# from the GitHub CLI the user is already logged into, and store it beside the
# state file. No manual step, no token in the source code.
if (-not $NoToken) {
    try {
        $ghToken = & gh auth token 2>$null
        if ($LASTEXITCODE -eq 0 -and $ghToken) {
            if (-not (Test-Path $DataDir)) { New-Item -ItemType Directory -Path $DataDir -Force | Out-Null }
            $tokenFile = Join-Path $DataDir "update-token.txt"
            $ghToken.Trim() | Out-File -FilePath $tokenFile -Encoding utf8 -NoNewline
            Write-Host "Update token saved (private repo updates will work)." -ForegroundColor Green
        } else {
            Write-Host "gh not logged in  you can paste a token in Preferences > Updates." -ForegroundColor Yellow
        }
    } catch {
        Write-Host "Could not read the GitHub token (set one in Preferences > Updates)." -ForegroundColor Yellow
    }
}

# --- Start menu / desktop shortcut ------------------------------------------
try {
    $exePath = Join-Path $TargetDir "flowget.exe"
    $WshShell = New-Object -ComObject WScript.Shell
    $startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\FlowGet.lnk"
    $desktop = Join-Path $env:USERPROFILE "Desktop\FlowGet.lnk"
    foreach ($lnk in @($startMenu, $desktop)) {
        $shortcut = $WshShell.CreateShortcut($lnk)
        $shortcut.TargetPath = $exePath
        $shortcut.WorkingDirectory = $TargetDir
        $shortcut.Description = "FlowGet Download Manager"
        $shortcut.Save()
    }
    Write-Host "Shortcuts created (Start menu + Desktop)." -ForegroundColor Green
} catch {
    Write-Host "Shortcuts could not be created: $_" -ForegroundColor Yellow
}

# --- Installed version -------------------------------------------------------
$version = (Select-String -Path (Join-Path $AppDir "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
if ($version) {
    $version | Out-File -FilePath (Join-Path $TargetDir "version.txt") -Encoding ascii -NoNewline
    Write-Host "Installed version: $version" -ForegroundColor Green
}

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
