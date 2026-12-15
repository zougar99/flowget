$ErrorActionPreference = 'Stop'
$WinUiDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectDir = Join-Path $WinUiDir 'FlowGet.WinUI'
$RepoRoot = (Resolve-Path (Join-Path $WinUiDir '..\..')).Path
$Artifacts = Join-Path $WinUiDir 'artifacts'

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'Run this script on Windows with the Windows App SDK prerequisites installed.' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Rust/Cargo is required to build the existing download engine.' }
if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) { throw '.NET 8 SDK is required to build the WinUI application.' }
$Iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
if (-not $Iscc) { throw 'Inno Setup 6 with iscc.exe on PATH is required to create FlowGet-Setup.exe.' }

New-Item -ItemType Directory -Force -Path $Artifacts | Out-Null
Push-Location $RepoRoot
try {
    cargo build --release --manifest-path app/src-tauri/Cargo.toml --bin flowget-backend
    if ($LASTEXITCODE -ne 0) { throw 'Rust backend build failed.' }

    dotnet publish $ProjectDir -c Release -r win-x64 --self-contained true `
        -p:WindowsAppSDKSelfContained=true `
        -v:diag `
        -o (Join-Path $Artifacts 'publish')
    if ($LASTEXITCODE -ne 0) { throw '.NET WinUI publish failed.' }
    if (-not (Test-Path (Join-Path $Artifacts 'publish\FlowGet.WinUI.exe'))) { throw 'The WinUI executable was not produced.' }
    if (-not (Test-Path (Join-Path $Artifacts 'publish\flowget-backend.exe'))) { throw 'The Rust backend was not included in the published app.' }

    $IconFile = Join-Path $RepoRoot 'app\src-tauri\icons\icon.ico'
    & $Iscc.Source "/DSourceDir=$(Join-Path $Artifacts 'publish')" "/DOutputDir=$Artifacts" "/DIconFile=$IconFile" (Join-Path $WinUiDir 'installer\FlowGet.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup installer build failed.' }
    if (-not (Test-Path (Join-Path $Artifacts 'FlowGet-Setup.exe'))) { throw 'The Inno Setup compiler did not create FlowGet-Setup.exe.' }
    Write-Host "Installer created: $(Join-Path $Artifacts 'FlowGet-Setup.exe')"
}
finally {
    Pop-Location
}
