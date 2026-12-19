$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Out = Join-Path $PSScriptRoot 'artifacts'
$Iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
if (-not $Iscc) { throw 'Inno Setup 6 is required on PATH.' }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Push-Location $Root
try {
    cargo build --release --bin flowget
    if ($LASTEXITCODE -ne 0) { throw 'Rust desktop build failed.' }
    $Executable = Join-Path $Root 'target\release\flowget.exe'
    if (-not (Test-Path $Executable)) { throw 'The Rust desktop executable was not produced.' }
    $Icon = Join-Path $Root 'app\backend\icons\icon.ico'
    & $Iscc.Source "/DSourceDir=$(Split-Path $Executable)" "/DOutputDir=$Out" "/DIconFile=$Icon" (Join-Path $PSScriptRoot 'FlowGet.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
    if (-not (Test-Path (Join-Path $Out 'FlowGet-Setup.exe'))) { throw 'Installer was not produced.' }
}
finally { Pop-Location }
