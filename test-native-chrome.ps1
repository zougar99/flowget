<#
.SYNOPSIS
    Tests the native messaging host the way the browser really uses it.

.DESCRIPTION
    Chrome starts the host for every message, writes the framed message and
    then KEEPS THE PIPE OPEN while it waits for the answer. A host that waits
    for a second message never ends, and the browser waits forever: the
    extension never hears back and the user sees nothing.

    This script does exactly what Chrome does:
      * it starts flowget-host.exe (through cmd, so the answer goes to a file
        and is read byte by byte, the way the browser reads it),
      * it writes one framed message on the pipe of the input,
      * it leaves the pipe open,
      * it waits for the answer.

    A host that answers here answers in the browser too.

.EXAMPLE
    .\test-native-chrome.ps1 -Action ping
    .\test-native-chrome.ps1 -Action download -Url "https://example.com/file.zip"
#>
param(
    [ValidateSet("ping", "status", "show", "download", "sniff_media", "get_settings", "about")]
    [string]$Action = "ping",
    [string]$Url = "https://example.com/sample-file.zip",
    [string]$Filename = "",
    [string]$HostExe = "",
    [int]$TimeoutSeconds = 25
)

$ErrorActionPreference = "Stop"

if (-not $HostExe) {
    $HostExe = Join-Path $env:LOCALAPPDATA "FlowGet\flowget-host.exe"
    if (-not (Test-Path $HostExe)) {
        $HostExe = Join-Path $PSScriptRoot "target\release\flowget-host.exe"
    }
}
if (-not (Test-Path $HostExe)) {
    throw "flowget-host.exe not found"
}

$payload = @{ action = $Action }
switch ($Action) {
    "download" {
        $payload.url = $Url
        $payload.filename = if ($Filename) { $Filename } else { [System.IO.Path]::GetFileName($Url) }
        $payload.referrer = "https://example.com/"
    }
    "sniff_media" { $payload.url = $Url }
}
$json = $payload | ConvertTo-Json -Compress

Write-Host "Host  : $HostExe" -ForegroundColor DarkGray
Write-Host "Send  : $json" -ForegroundColor DarkGray

$work = Join-Path $env:TEMP ("flowget-native-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work -Force | Out-Null
$outFile = Join-Path $work "out.bin"
$errFile = Join-Path $work "err.txt"

# cmd carries the answer of the host into a file, so the bytes are read the
# way the browser reads them (a length and then the message).
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $env:ComSpec
$psi.Arguments = "/c `"`"$HostExe`" > `"$outFile`" 2> `"$errFile`"`""
$psi.RedirectStandardInput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$process = [System.Diagnostics.Process]::Start($psi)

$body = [System.Text.Encoding]::UTF8.GetBytes($json)
$frame = New-Object byte[] (4 + $body.Length)
[System.BitConverter]::GetBytes([UInt32]$body.Length).CopyTo($frame, 0)
$body.CopyTo($frame, 4)

# The message is written and the pipe stays open: this is what Chrome does.
$process.StandardInput.BaseStream.Write($frame, 0, $frame.Length)
$process.StandardInput.BaseStream.Flush()

$watch = [System.Diagnostics.Stopwatch]::StartNew()
$answer = $null
while ($watch.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
    if (Test-Path $outFile) {
        $stream = $null
        try {
            $stream = New-Object System.IO.FileStream(
                $outFile,
                [System.IO.FileMode]::Open,
                [System.IO.FileAccess]::Read,
                [System.IO.FileShare]::ReadWrite
            )
            if ($stream.Length -ge 4) {
                $header = New-Object byte[] 4
                [void]$stream.Read($header, 0, 4)
                $size = [System.BitConverter]::ToUInt32($header, 0)
                if ($stream.Length -ge (4 + $size)) {
                    $body = New-Object byte[] $size
                    [void]$stream.Read($body, 0, $size)
                    $answer = [System.Text.Encoding]::UTF8.GetString($body)
                    break
                }
            }
        } catch {
            # The file is still being written.
        } finally {
            if ($stream) { $stream.Close() }
        }
    }
    Start-Sleep -Milliseconds 100
}
$watch.Stop()

if (-not $answer) {
    Write-Host "FAIL: no answer in $TimeoutSeconds s (the host waits for a second message)." -ForegroundColor Red
    $err = Get-Content $errFile -Raw -ErrorAction SilentlyContinue
    if ($err) { Write-Host "stderr: $err" -ForegroundColor DarkGray }
    try { $process.Kill() } catch {}
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    exit 1
}

Write-Host "Recv  : $answer" -ForegroundColor Green
Write-Host ("Time  : {0:N2} s" -f $watch.Elapsed.TotalSeconds) -ForegroundColor DarkGray

try { $process.WaitForExit(3000) | Out-Null } catch {}
if (-not $process.HasExited) { try { $process.Kill() } catch {} }
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue

try {
    $obj = $answer | ConvertFrom-Json
    if ($obj.status -eq "ok") {
        Write-Host "OK - the browser gets its answer." -ForegroundColor Green
        exit 0
    }
    Write-Host "The host answered with an error." -ForegroundColor Yellow
    exit 2
} catch {
    Write-Host "The answer is not valid JSON." -ForegroundColor Red
    exit 3
}
