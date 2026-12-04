# Installs the browser companion the way a real download manager does it.
#
#   powershell -ExecutionPolicy Bypass -File install-v2.ps1                 # Chrome / Edge
#   powershell -ExecutionPolicy Bypass -File install-v2.ps1 -Browser firefox
#   powershell -ExecutionPolicy Bypass -File install-v2.ps1 -Browser firefox -DryRun
#
# What can be automated and what cannot:
#
#   Firefox: a policy file (distribution\policies.json) force-installs the
#            extension from a local .xpi, with no click and no "Developer mode".
#
#   Chrome / Edge: Google only lets an extension install itself through the
#            Web Store, an enterprise policy with an update URL, or the
#            "Load unpacked" button. A package of this size has no update
#            server, so the script prepares everything and opens the page:
#            one click is left to the user. -PackCrx builds a signed .crx for
#            an enterprise deployment (it gets a new id unless the key is the
#            one the manifest was pinned with).
param(
    [ValidateSet("chrome", "edge", "firefox")]
    [string]$Browser = "chrome",
    [switch]$DryRun,
    [switch]$PackCrx
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$build = Join-Path $root "build"
$chromeDir = Join-Path $root "chrome"
$firefoxDir = Join-Path $root "firefox"

function Write-Step([string]$text) {
    Write-Host " - $text" -ForegroundColor Gray
}

Write-Host "=== FlowGet browser companion ($Browser) ===" -ForegroundColor Cyan

# 1. The two folders are generated from shared/ so they are never stale.
Write-Host "`nBuilding the extension..." -ForegroundColor Yellow
& powershell -ExecutionPolicy Bypass -File (Join-Path $root "build.ps1")
if ($LASTEXITCODE -ne 0) { throw "the extension could not be built" }

New-Item -ItemType Directory -Force -Path $build | Out-Null

if ($Browser -eq "firefox") {
    # 2. The .xpi: a zip of the folder, with manifest.json at its root. The zip
    # is written with the .NET API, so the separators inside are "/" (the zip
    # standard) and Firefox finds the icons of the subfolders.
    Add-Type -AssemblyName System.IO.Compression.FileSystem | Out-Null
    $zip = Join-Path $build "flowget-firefox.zip"
    $xpi = Join-Path $build "flowget-firefox.xpi"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    if (Test-Path $xpi) { Remove-Item $xpi -Force }
    # The entries are added by hand so every name uses the "/" of the zip
    # standard: an old PowerShell writes "\" and Firefox then cannot find the
    # manifest or the icons.
    $archive = [System.IO.Compression.ZipFile]::Open($zip, "Create")
    try {
        Get-ChildItem -Path $firefoxDir -Recurse -File | ForEach-Object {
            $name = $_.FullName.Substring($firefoxDir.Length + 1).Replace("\", "/")
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $_.FullName, $name, "Optimal") | Out-Null
        }
    } finally {
        $archive.Dispose()
    }
    Move-Item $zip $xpi -Force
    Write-Host "XPI ready: $xpi" -ForegroundColor Green

    # 3. The policy that force-installs it.
    $url = "file:///" + ($xpi -replace "\\", "/")
    $policy = [ordered]@{
        policies = [ordered]@{
            ExtensionSettings = [ordered]@{
                "flowget@flowget.app" = [ordered]@{
                    installation_mode = "force_installed"
                    install_url       = $url
                }
            }
        }
    }
    $policyText = $policy | ConvertTo-Json -Depth 8
    $policyDir = Join-Path $build "firefox-policy"
    New-Item -ItemType Directory -Force -Path $policyDir | Out-Null
    $policyPath = Join-Path $policyDir "policies.json"
    Set-Content -Path $policyPath -Value $policyText -Encoding utf8
    Write-Host "Policy:    $policyPath" -ForegroundColor Green

    # 4. Firefox reads it from its own installation folder.
    $targets = @(
        (Join-Path $env:ProgramFiles "Mozilla Firefox\distribution"),
        (Join-Path ${env:ProgramFiles(x86)} "Mozilla Firefox\distribution")
    ) | Where-Object { $_ -and (Test-Path (Split-Path $_ -Parent)) }

    if ($DryRun) {
        Write-Step "Dry run: nothing is copied."
    } elseif (-not $targets) {
        Write-Host "Firefox was not found in Program Files: copy the policy by hand." -ForegroundColor Yellow
    } else {
        foreach ($dir in $targets) {
            try {
                New-Item -ItemType Directory -Force -Path $dir | Out-Null
                Copy-Item $policyPath (Join-Path $dir "policies.json") -Force
                Write-Host "Installed: $dir\policies.json" -ForegroundColor Green
            } catch {
                Write-Host "Could not write $dir (run the script as administrator)." -ForegroundColor Yellow
            }
        }
    }
    Write-Host "`nRestart Firefox: the companion is installed and enabled." -ForegroundColor Cyan
    exit 0
}

# --- Chrome / Edge ---------------------------------------------------------
$exe = $null
if ($Browser -eq "chrome") {
    $exe = @(
        (Join-Path $env:ProgramFiles "Google\Chrome\Application\chrome.exe"),
        (Join-Path ${env:ProgramFiles(x86)} "Google\Chrome\Application\chrome.exe"),
        (Join-Path $env:LOCALAPPDATA "Google\Chrome\Application\chrome.exe")
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    $page = "chrome://extensions"
} else {
    $exe = @(
        (Join-Path ${env:ProgramFiles(x86)} "Microsoft\Edge\Application\msedge.exe"),
        (Join-Path $env:ProgramFiles "Microsoft\Edge\Application\msedge.exe")
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    $page = "edge://extensions"
}

if ($PackCrx) {
    if (-not $exe) {
        Write-Host "The browser was not found: a .crx cannot be packed here." -ForegroundColor Yellow
    } else {
        Write-Step "Packing a .crx (the browser writes it next to the folder)..."
        & $exe "--pack-extension=$chromeDir" | Out-Null
        $crx = "$chromeDir.crx"
        if (Test-Path $crx) {
            Move-Item $crx (Join-Path $build "flowget-chrome.crx") -Force
            Write-Host "CRX ready: $build\flowget-chrome.crx" -ForegroundColor Green
            Write-Host "Note: a new key gives a new extension id; the native host manifest must be updated for that id." -ForegroundColor Yellow
        } else {
            Write-Host "The browser did not write the .crx." -ForegroundColor Yellow
        }
    }
}

$folder = $chromeDir
Write-Host "`nThe last step is one click (Google does not allow it to be scripted):" -ForegroundColor Cyan
Write-Step "the page $page opens"
Write-Step "turn 'Developer mode' on (top right)"
Write-Step "click 'Load unpacked' and choose: $folder"

if (-not $DryRun -and $exe) {
    Start-Process -FilePath $exe -ArgumentList $page
    Start-Process explorer.exe -ArgumentList $folder
}
Write-Host "`nThe id must stay lipnnafdccpiiccngcfnmcadeapcolah (it is pinned in the manifest)," -ForegroundColor Gray
Write-Host "otherwise the native host does not answer the extension." -ForegroundColor Gray
