$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Out = Join-Path $PSScriptRoot 'artifacts'
$Stage = Join-Path $Out 'native-package'
$Iscc = Get-Command iscc.exe -ErrorAction SilentlyContinue
if (-not $Iscc) { throw 'Inno Setup 6 is required on PATH.' }
$SevenZip = Get-Command 7z.exe -ErrorAction SilentlyContinue
if (-not $SevenZip) {
    $SevenZipPath = Join-Path ${env:ProgramFiles} '7-Zip\7z.exe'
    if (-not (Test-Path $SevenZipPath)) { throw '7-Zip is required to unpack the software OpenGL renderer.' }
} else { $SevenZipPath = $SevenZip.Source }

New-Item -ItemType Directory -Force -Path $Out, $Stage | Out-Null
Push-Location $Root
try {
    cargo build --release --bin flowget
    if ($LASTEXITCODE -ne 0) { throw 'Rust desktop build failed.' }
    $Executable = Join-Path $Root 'target\release\flowget.exe'
    if (-not (Test-Path $Executable)) { throw 'The Rust desktop executable was not produced.' }
    Copy-Item $Executable (Join-Path $Stage 'flowget.exe') -Force

    # Application-local Mesa provides OpenGL on Windows machines with old or
    # missing graphics drivers. The version and hash are pinned; the libraries
    # are installed only beside FlowGet, never into Windows system directories.
    $Archive = Join-Path $Out 'mesa3d-26.2.8-release-msvc.7z'
    $MesaDir = Join-Path $Out 'mesa-extracted'
    $MesaUrl = 'https://github.com/pal1000/mesa-dist-win/releases/download/26.2.8/mesa3d-26.2.8-release-msvc.7z'
    $MesaSha256 = 'e4d6da116961fc5ab94c0b94ec3717a2f1c6fb93571d39f7544a20bb56c13c53'
    if (-not (Test-Path $Archive)) { Invoke-WebRequest -Uri $MesaUrl -OutFile $Archive }
    if ((Get-FileHash $Archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $MesaSha256) {
        throw 'Mesa archive checksum mismatch. Remove the cached archive and retry.'
    }
    & $SevenZipPath x $Archive "-o$MesaDir" -y | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Could not extract the Mesa archive.' }
    $Gl = Get-ChildItem $MesaDir -Filter opengl32.dll -Recurse | Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1
    if (-not $Gl) { throw 'Mesa x64 OpenGL driver was not found.' }
    $Gallium = Join-Path $Gl.Directory.FullName 'libgallium_wgl.dll'
    if (-not (Test-Path $Gallium)) { throw 'Mesa x64 Gallium driver was not found.' }
    Copy-Item $Gl.FullName, $Gallium -Destination $Stage -Force
    Copy-Item (Join-Path $PSScriptRoot 'THIRD_PARTY_NOTICES.txt') $Stage -Force
    Copy-Item (Join-Path $PSScriptRoot 'third_party') $Stage -Recurse -Force

    $Icon = Join-Path $Root 'app\backend\icons\icon.ico'
    & $Iscc.Source "/DSourceDir=$Stage" "/DOutputDir=$Out" "/DIconFile=$Icon" (Join-Path $PSScriptRoot 'FlowGet.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
    if (-not (Test-Path (Join-Path $Out 'FlowGet-Setup.exe'))) { throw 'Installer was not produced.' }
}
finally { Pop-Location }
