<#
.SYNOPSIS
    Tests the FlowGet browser bridge (native messaging protocol) end to end.
.DESCRIPTION
    Sends a real native messaging message to flowget-host.exe exactly the way
    Chrome does (4-byte little-endian length + UTF-8 JSON) and prints the
    answer. Use it to check the wiring without a browser.

.EXAMPLE
    .\test-bridge.ps1
    .\test-bridge.ps1 -Action download -Url "https://example.com/file.zip"
#>

param(
    [ValidateSet("ping", "status", "show", "download", "sniff_media", "get_settings", "set_settings", "list", "get_categories", "grab_page", "open_browser_settings", "browser_history", "pause", "resume", "remove", "open")]
    [string]$Action = "ping",
    [string]$Url = "https://example.com/sample-file.zip",
    [string]$Filename = "",
    [string]$HostExe = "",
    [int]$TimeoutSeconds = 20
)

$ErrorActionPreference = "Stop"

if (-not $HostExe) {
    $HostExe = Join-Path $PSScriptRoot "target\release\flowget-host.exe"
    if (-not (Test-Path $HostExe)) {
        $HostExe = Join-Path $PSScriptRoot "target\debug\flowget-host.exe"
    }
}
if (-not (Test-Path $HostExe)) {
    throw "flowget-host.exe not found. Build it first: cargo build --release"
}

$payload = @{ action = $Action }
switch ($Action) {
    "download" {
        $payload.url = $Url
        $payload.filename = if ($Filename) { $Filename } else { [System.IO.Path]::GetFileName($Url) }
        $payload.referrer = "https://example.com/"
    }
    "sniff_media" { $payload.url = $Url }
    "grab_page" { $payload.url = $Url }
    "pause" { $payload.id = [uint64]($Url -as [long]) }
    "resume" { $payload.id = [uint64]($Url -as [long]) }
    "remove" { $payload.id = [uint64]($Url -as [long]) }
    "open" { $payload.id = [uint64]($Url -as [long]) }
    "set_settings" {
        $payload.settings = @{
            autoCapture   = $true
            notifications = $false
            media         = $true
            fileTypes     = "zip mp4 pdf m3u8"
            excludedSites = "*.microsoft.com`n*.example.com"
            menuDownload  = $true
            menuSniff     = $false
            menuOpen      = $true
        }
    }
}

$json = $payload | ConvertTo-Json -Compress
Write-Host "Host : $HostExe" -ForegroundColor DarkGray
Write-Host "Send : $json" -ForegroundColor DarkGray

# The message is framed exactly like the browser does it: a 4-byte
# little-endian length followed by the UTF-8 JSON.
$body = [System.Text.Encoding]::UTF8.GetBytes($json)
$frame = New-Object byte[] (4 + $body.Length)
[System.BitConverter]::GetBytes([UInt32]$body.Length).CopyTo($frame, 0)
$body.CopyTo($frame, 4)

$stamp = "flowget-bridge-$PID-" + [DateTime]::UtcNow.Ticks
$inFile = Join-Path $env:TEMP "$stamp-in.bin"
$outFile = Join-Path $env:TEMP "$stamp-out.bin"
[System.IO.File]::WriteAllBytes($inFile, $frame)
if (Test-Path $outFile) { Remove-Item $outFile -Force }

# The host reads stdin until EOF and writes the answer to stdout, so plain
# file redirection is enough (and much more reliable than pipes).
$process = Start-Process -FilePath $HostExe `
    -RedirectStandardInput $inFile `
    -RedirectStandardOutput $outFile `
    -RedirectStandardError "$outFile.err" `
    -NoNewWindow -PassThru
if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
    Write-Host "FAIL: the host did not answer within $TimeoutSeconds s." -ForegroundColor Red
    try { $process.Kill() } catch {}
    exit 1
}

$err = ""
if (Test-Path "$outFile.err") {
    $err = (Get-Content "$outFile.err" -Raw -ErrorAction SilentlyContinue)
    # The file can still be locked by the app the host started.
    Remove-Item "$outFile.err" -Force -ErrorAction SilentlyContinue
}

if (-not (Test-Path $outFile)) {
    Write-Host "FAIL: the host wrote no answer." -ForegroundColor Red
    if ($err) { Write-Host "stderr: $err" -ForegroundColor Red }
    exit 1
}

# The app the host starts can still hold the output file open, so it is read
# with a sharing mode that allows that. The redirection is closed a moment
# after the process ends, so a short wait is needed.
$raw = @()
for ($attempt = 0; $attempt -lt 20; $attempt++) {
    if (Test-Path $outFile) {
        try {
            $stream = New-Object System.IO.FileStream(
                $outFile,
                [System.IO.FileMode]::Open,
                [System.IO.FileAccess]::Read,
                [System.IO.FileShare]::ReadWrite
            )
            try {
                $raw = New-Object byte[] $stream.Length
                $stream.Read($raw, 0, $raw.Length) | Out-Null
            } finally {
                $stream.Close()
            }
        } catch {
            $raw = @()
        }
    }
    if ($raw.Length -ge 4) { break }
    Start-Sleep -Milliseconds 100
}
Remove-Item $inFile, $outFile -Force -ErrorAction SilentlyContinue
if ($err) { Write-Host "stderr: $err" -ForegroundColor DarkGray }
if ($raw.Length -lt 4) {
    Write-Host "FAIL: the answer is too short." -ForegroundColor Red
    exit 1
}

$size = [System.BitConverter]::ToUInt32($raw, 0)
if ($raw.Length -lt (4 + $size)) {
    Write-Host "FAIL: the answer was cut short." -ForegroundColor Red
    exit 1
}
$answer = [System.Text.Encoding]::UTF8.GetString($raw, 4, $size)

Write-Host "Recv : $answer" -ForegroundColor Green
try {
    $obj = $answer | ConvertFrom-Json
    if ($obj.status -eq "ok") {
        Write-Host "OK" -ForegroundColor Green
        exit 0
    }
    Write-Host "The host answered with an error." -ForegroundColor Yellow
    exit 2
} catch {
    Write-Host "The answer is not valid JSON." -ForegroundColor Red
    exit 3
}
