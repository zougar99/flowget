<#
.SYNOPSIS
    Updates the native messaging manifests with a Chrome / Edge extension id.
.DESCRIPTION
    The FlowGet extension carries a fixed public key, so its id is stable and
    this script is only needed when the id is changed on purpose (for example
    after switching to a published extension).

    It rewrites the installed manifests in %LOCALAPPDATA%\FlowGet and the copies
    kept inside the project.
#>

param(
    [Parameter(Mandatory=$true)]
    [string]$ExtensionId
)

$ErrorActionPreference = "Stop"

$ExtensionDir = Split-Path $PSScriptRoot -Parent
$TargetDir = Join-Path $env:LOCALAPPDATA "FlowGet"
$HostName = "com.flowget.host"

$targets = @(
    (Join-Path $TargetDir "flowget-host-manifest.json"),
    (Join-Path $ExtensionDir "chrome\flowget-host-manifest.json")
)

$updated = 0
foreach ($path in $targets) {
    if (-not (Test-Path $path)) {
        continue
    }
    $manifest = Get-Content $path -Raw | ConvertFrom-Json
    $manifest.allowed_origins = @("chrome-extension://$ExtensionId/")
    $manifest | ConvertTo-Json -Depth 5 | Out-File -FilePath $path -Encoding utf8
    Write-Host "Updated: $path" -ForegroundColor Green
    $updated++
}

if ($updated -eq 0) {
    Write-Host "No manifest found. Run install.ps1 first." -ForegroundColor Yellow
    exit 1
}

# The Firefox manifest lists the add-on id, not the Chrome id: leave it alone.
Write-Host "Extension id: $ExtensionId" -ForegroundColor Cyan
Write-Host "Reload the extension in chrome://extensions/ and restart the browser." -ForegroundColor Yellow
