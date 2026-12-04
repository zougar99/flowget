# Builds both browsers' folders from `shared/`.
#
#   powershell -ExecutionPolicy Bypass -File build.ps1
#   powershell -ExecutionPolicy Bypass -File build.ps1 -Enterprise   # adds the blocking interception
#
# The result:
#   chrome/   -> load unpacked in chrome://extensions (Developer mode)
#   firefox/  -> load temporary in about:debugging
#
# `-Enterprise` adds `webRequestBlocking` to the Chrome manifest. Chrome only
# accepts that permission for extensions installed through policy, so use it
# only together with install-v2.ps1 (the forcelist entry).

param(
    [switch]$Enterprise,
    [string]$Out = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$shared = Join-Path $root "shared"

$targets = @("chrome", "firefox")
foreach ($target in $targets) {
    $dir = Join-Path $root $target
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    foreach ($name in @("core.js", "background.js", "content.js", "popup.html", "popup.js")) {
        Copy-Item (Join-Path $shared $name) (Join-Path $dir $name) -Force
    }
    $icons = Join-Path $dir "icons"
    if (-not (Test-Path $icons)) { New-Item -ItemType Directory -Force -Path $icons | Out-Null }
    foreach ($size in @(16, 32, 48, 128)) {
        $source = Join-Path $root "..\assets\flowget-$size.png"
        if (-not (Test-Path $source)) { $source = Join-Path $root "..\extension\chrome\icons\icon$size.png" }
        if (Test-Path $source) { Copy-Item $source (Join-Path $icons "icon$size.png") -Force }
    }
}

if ($Enterprise) {
    $manifestPath = Join-Path $root "chrome\manifest.json"
    $manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
    if ($manifest.permissions -notcontains "webRequest") { $manifest.permissions += "webRequest" }
    if ($manifest.permissions -notcontains "webRequestBlocking") { $manifest.permissions += "webRequestBlocking" }
    $manifest | ConvertTo-Json -Depth 10 | Set-Content $manifestPath -Encoding utf8
    Write-Host "chrome/manifest.json: blocking interception enabled (policy install required)."
}

# The two folders must be self-contained: a manifest cannot reach ../shared.
$missing = @()
foreach ($target in $targets) {
    foreach ($name in @("core.js", "background.js", "content.js", "popup.html", "popup.js", "manifest.json")) {
        if (-not (Test-Path (Join-Path $root "$target\$name"))) { $missing += "$target/$name" }
    }
}
if ($missing.Count -gt 0) {
    throw "missing files: $($missing -join ', ')"
}
Write-Host "Built: chrome/ and firefox/ (shared sources copied)."
