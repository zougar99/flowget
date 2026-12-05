<#
.SYNOPSIS
    Builds FlowGet-Setup.exe - a single self-contained installer.
.DESCRIPTION
    1. builds the app release binaries
    2. collects the binaries + browser extension into installer/payload
    3. embeds that folder as payload.zip
    4. builds the egui installer and copies it to FlowGet-Setup.exe
#>
$ErrorActionPreference = "Stop"
$Root = $PSScriptRoot
$Installer = Join-Path $Root "installer"
$Payload = Join-Path $Installer "payload"
$Zip = Join-Path $Installer "payload.zip"
$Cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"

Write-Host "=== Building FlowGet-Setup.exe ===" -ForegroundColor Cyan

# 1. App release.
Write-Host "`nBuilding app release..." -ForegroundColor Yellow
Push-Location $Root
& $Cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
& $Cargo run --release --bin make-icons | Out-Null
Pop-Location

# 2. Payload folder.
if (Test-Path $Payload) { Remove-Item $Payload -Recurse -Force }
New-Item -ItemType Directory -Path $Payload -Force | Out-Null
foreach ($exe in @("flowget.exe", "flowget-host.exe")) {
    $src = Join-Path $Root "target\release\$exe"
    if (-not (Test-Path $src)) { throw "Missing $src" }
    Copy-Item $src (Join-Path $Payload $exe) -Force
}
# The browser extension (v2) is built from its shared sources first, so the
# payload always ships the current files.
$ExtensionRoot = Join-Path $Root "extension-v2"
Push-Location $ExtensionRoot
& powershell -ExecutionPolicy Bypass -File (Join-Path $ExtensionRoot "build.ps1") | Out-Null
Pop-Location
$ExtensionPayload = Join-Path $Payload "extension"
New-Item -ItemType Directory -Path $ExtensionPayload -Force | Out-Null
foreach ($browser in @("chrome", "firefox")) {
    Copy-Item (Join-Path $ExtensionRoot "$browser") (Join-Path $ExtensionPayload $browser) -Recurse -Force
}
Copy-Item (Join-Path $ExtensionRoot "README.md") (Join-Path $ExtensionPayload "README.md") -Force
# The mark: the wizard shows it, and the copy in the payload is what the
# shortcuts and the uninstall entry point at.
$Assets = Join-Path $Root "assets"
if (Test-Path (Join-Path $Assets "flowget.ico")) {
    Copy-Item (Join-Path $Assets "flowget.ico") (Join-Path $Payload "flowget.ico") -Force
    Copy-Item (Join-Path $Assets "flowget.ico") (Join-Path $Installer "icon.ico") -Force
}
$version = (Select-String -Path (Join-Path $Root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
$version | Out-File -FilePath (Join-Path $Payload "version.txt") -Encoding ascii -NoNewline
Write-Host "Payload ready (version $version)" -ForegroundColor Green

# 3. Embed as zip.
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path (Join-Path $Payload '*') -DestinationPath $Zip -CompressionLevel Optimal
Write-Host "Embedded payload: $((Get-Item $Zip).Length) bytes" -ForegroundColor Green

# 4. Build the installer.
Write-Host "`nBuilding installer..." -ForegroundColor Yellow
Push-Location $Installer
& $Cargo build --release
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }
Pop-Location

# The mark inside the wizard itself: the setup exe is built after the app's
# icons were drawn, so it is patched here (the same routine, on the same file
# name the app's own exe gets).
Push-Location $Root
& $Cargo run --release --bin make-icons | Out-Null
Pop-Location

$setup = Join-Path $Installer "target\release\flowget-setup.exe"
$out = Join-Path $Root "FlowGet-Setup.exe"
Copy-Item $setup $out -Force
Write-Host "`n=== Ready: $out ===" -ForegroundColor Cyan
Write-Host "Size: $((Get-Item $out).Length) bytes" -ForegroundColor Gray
Write-Host "Run it to install. Run 'FlowGet-Setup.exe --uninstall' to remove." -ForegroundColor Gray
