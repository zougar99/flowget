<#
.SYNOPSIS
    Builds a portable FlowGet release package (zip) for a key, VPS or RDP box.
.DESCRIPTION
    * builds the release binaries (flowget.exe + flowget-host.exe)
    * draws the icons
    * collects the binaries, the extension and a short usage note into a
      versioned folder, then zips it
    * the packaged app runs with --portable, so nothing is written to the
      user profile: runtime data stays beside the executable
#>

param(
    [string]$Version = "0.7.2",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$AppDir = $PSScriptRoot
$ProjectRoot = Split-Path $AppDir -Parent
$ReleaseDir = Join-Path $AppDir "target\release"
$PackageRoot = Join-Path $AppDir "target\package"
$PackageDir = Join-Path $PackageRoot "flowget-portable-$Version"
$ZipPath = Join-Path $PackageRoot "flowget-portable-$Version.zip"

Write-Host "=== FlowGet portable packaging ($Version) ===" -ForegroundColor Cyan

if (-not $SkipBuild) {
    Write-Host "`nBuilding release..." -ForegroundColor Yellow
    Push-Location $AppDir
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" run --release --bin make-icons | Out-Null
    Pop-Location
}

if (Test-Path $PackageDir) { Remove-Item $PackageDir -Recurse -Force }
New-Item -ItemType Directory -Path $PackageDir -Force | Out-Null

foreach ($exe in @("flowget.exe", "flowget-host.exe")) {
    $source = Join-Path $ReleaseDir $exe
    if (-not (Test-Path $source)) { throw "Missing binary: $source" }
    Copy-Item $source (Join-Path $PackageDir $exe) -Force
    Write-Host "Included: $exe" -ForegroundColor Green
}

# The browser extension (built by extension-v2/build.ps1), ready to load
# unpacked from the package.
$ExtensionRoot = Join-Path $AppDir "extension-v2"
$ExtensionOut = Join-Path $PackageDir "extension"
New-Item -ItemType Directory -Path $ExtensionOut -Force | Out-Null
foreach ($browser in @("chrome", "firefox")) {
    Copy-Item (Join-Path $ExtensionRoot "$browser") (Join-Path $ExtensionOut $browser) -Recurse -Force
}

$note = @"
FlowGet portable $Version
=========================

Run:   flowget.exe --portable
       (all runtime data - state, settings, inbox, logs - stays in this folder)

Browser bridge:
  * load extension\chrome as an unpacked extension in Chrome / Edge
    (Developer mode -> Load unpacked). The id is pinned and never changes.
  * in Firefox use about:debugging -> Load Temporary Add-on ->
    extension\firefox\manifest.json.

  The browser companion talks to the app through the native messaging host
  (flowget-host.exe), so no local port is opened. The setup.exe registers the
  host for a normal install; a portable copy does the same with
  `install.ps1 -SkipBuild -NoToken` from the source tree.

Local control (app must be running):
  flowget.exe status | list | add <url> [--name N] [--folder D] [--mirror URL]
  flowget.exe token              (the value of X-FlowGet-Token)
  GET  http://127.0.0.1:1004/status | /list   (needs X-FlowGet-Token)
  GET  http://127.0.0.1:1004/help
  POST http://127.0.0.1:1004/add   (JSON or url=...&name=...; needs the token)

  Use --api-port <port> if 1004 is taken (e.g. on a shared VPS).

Ports (loopback only): 1003 native IPC, 1004 HTTP API (token).
"@
$note | Out-File -FilePath (Join-Path $PackageDir "README.txt") -Encoding utf8

if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
Compress-Archive -Path $PackageDir -DestinationPath $ZipPath -CompressionLevel Optimal
Write-Host "`nPackage ready: $ZipPath" -ForegroundColor Cyan
