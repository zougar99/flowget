<#
.SYNOPSIS
    Computes the Chrome / Edge extension ID of the FlowGet extension.
.DESCRIPTION
    The extension carries a fixed "key" in chrome\manifest.json, so its ID never
    changes between installs. Chrome only accepts an exact origin in the native
    messaging host manifest, so the ID is derived from that key here.
#>

param(
    [string]$ManifestPath = (Join-Path $PSScriptRoot "chrome\manifest.json")
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $ManifestPath)) {
    throw "Extension manifest not found: $ManifestPath"
}

$manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json
$key = $manifest.key
if (-not $key) {
    throw "The extension manifest has no 'key' field, so its ID is not stable."
}

$der = [Convert]::FromBase64String($key)
$sha = [System.Security.Cryptography.SHA256]::Create()
$hash = $sha.ComputeHash($der)

$builder = New-Object System.Text.StringBuilder
foreach ($b in $hash[0..15]) {
    foreach ($c in $b.ToString("x2").ToCharArray()) {
        [void]$builder.Append([char](97 + [Convert]::ToInt32([string]$c, 16)))
    }
}
$builder.ToString()
