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
Copy-Item (Join-Path $Root "extension") (Join-Path $Payload "extension") -Recurse -Force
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

$setup = Join-Path $Installer "target\release\flowget-setup.exe"
$out = Join-Path $Root "FlowGet-Setup.exe"
Copy-Item $setup $out -Force
Write-Host "`n=== Ready: $out ===" -ForegroundColor Cyan
Write-Host "Size: $((Get-Item $out).Length) bytes" -ForegroundColor Gray
Write-Host "Run it to install. Run 'FlowGet-Setup.exe --uninstall' to remove." -ForegroundColor Gray
