param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [Parameter(Mandatory = $true)][string]$TV,
    [ValidateSet('Share', 'Extend')][string]$Mode = 'Share',
    [ValidateRange(1, 7200)][int]$DurationSeconds = 3600,
    [string]$OutputDirectory,
    [switch]$TestTone
)
$ErrorActionPreference = 'Stop'
$receiverAddress = [Net.IPAddress]::Parse($TV)
if ($receiverAddress.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork) { throw 'Use the paired TV IPv4 address.' }
$applicationPath = (Resolve-Path -LiteralPath $Exe).Path
if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path (Split-Path -Parent $PSScriptRoot) ('archive/receiver-' + [guid]::NewGuid().ToString('N'))
}
$outputPath = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $outputPath) { throw 'Use a new output directory to preserve previous evidence.' }
New-Item -ItemType Directory -Path $outputPath | Out-Null
$reportPath = Join-Path $outputPath 'result.json'
$progressPath = Join-Path $outputPath 'progress.json'
$stopPath = Join-Path $outputPath 'stop.request'
$journalPath = Join-Path $env:LOCALAPPDATA 'AirWind/display-session.json'
function JournalHash {
    if (Test-Path -LiteralPath $journalPath) { return (Get-FileHash -LiteralPath $journalPath -Algorithm SHA256).Hash }
    return $null
}
$journalBefore = JournalHash
if ($Mode -eq 'Extend' -and $journalBefore) { throw 'Recover the existing display session in AirWind before testing extension.' }
$arguments = @('--engine-probe', '--tv', $receiverAddress.ToString(), '--video', '--seconds', $DurationSeconds,
    '--report', ('"' + $reportPath + '"'), '--progress-report', ('"' + $progressPath + '"'), '--stop-file', ('"' + $stopPath + '"'))
if ($Mode -eq 'Share') { $arguments += '--share' } else { $arguments += '--desktop' }
if ($TestTone) { $arguments += '--play-tone' }
$metadata = [ordered]@{
    exeSha256 = (Get-FileHash -LiteralPath $applicationPath -Algorithm SHA256).Hash.ToLowerInvariant()
    mode = $Mode; requestedSeconds = $DurationSeconds; startedUtc = [DateTime]::UtcNow.ToString('o')
    os = [Environment]::OSVersion.VersionString; sessionId = [Diagnostics.Process]::GetCurrentProcess().SessionId
    audibleTestTone = [bool]$TestTone; journalBefore = $journalBefore
}
$metadata | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outputPath 'environment.json') -Encoding UTF8
$samples = New-Object 'System.Collections.Generic.List[object]'
$timer = [Diagnostics.Stopwatch]::StartNew()
$process = Start-Process -FilePath $applicationPath -ArgumentList $arguments -WindowStyle Hidden -PassThru
Write-Output "Started $Mode test, PID $($process.Id). Reports: $outputPath"
Write-Output "For a graceful early stop, create this empty file: $stopPath"
$lastPrinted = -30
try {
    while (-not $process.HasExited) {
        if ($timer.Elapsed.TotalSeconds -gt $DurationSeconds + 90) { throw 'Receiver test exceeded its setup and completion allowance.' }
        $process.Refresh()
        if ($process.HasExited) { break }
        $progress = $null
        if (Test-Path -LiteralPath $progressPath) {
            try { $progress = Get-Content -LiteralPath $progressPath -Raw -Encoding UTF8 | ConvertFrom-Json } catch { }
        }
        $privateBytes = $process.PrivateMemorySize64
        $workingBytes = $process.WorkingSet64
        $cpuSeconds = $process.TotalProcessorTime.TotalSeconds
        $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($process.Id)" | Where-Object Name -eq 'ffmpeg.exe')
        foreach ($child in $children) {
            $encoder = Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
            if ($encoder) {
                $privateBytes += $encoder.PrivateMemorySize64; $workingBytes += $encoder.WorkingSet64
                $cpuSeconds += $encoder.TotalProcessorTime.TotalSeconds
            }
        }
        $sample = [pscustomobject][ordered]@{ elapsedSeconds = $timer.Elapsed.TotalSeconds; privateBytes = $privateBytes;
            workingBytes = $workingBytes; cpuSeconds = $cpuSeconds; progress = $progress }
        $samples.Add($sample)
        $sample | ConvertTo-Json -Compress -Depth 6 | Add-Content -LiteralPath (Join-Path $outputPath 'samples.jsonl') -Encoding UTF8
        if ($timer.Elapsed.TotalSeconds - $lastPrinted -ge 30) {
            Write-Output ("{0:N0}s: frames={1}; dropped={2}; audio underflows={3}; app+encoder private MB={4:N1}" -f
                $timer.Elapsed.TotalSeconds, $progress.metrics.frames, $progress.metrics.video_dropped,
                $progress.metrics.audio_underflows, ($privateBytes / 1MB))
            $lastPrinted = $timer.Elapsed.TotalSeconds
        }
        $null = $process.WaitForExit(5000)
    }
    $process.WaitForExit()
    if (-not (Test-Path -LiteralPath $reportPath)) { throw 'No final diagnostic report was written.' }
    $result = Get-Content -LiteralPath $reportPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $summary = [ordered]@{
        exitCode = $process.ExitCode; mode = $Mode; requestedSeconds = $DurationSeconds
        senderCompletedDuration = ($process.ExitCode -eq 0 -and $result.success -and $result.requested_duration_reached)
        receiverPictureAndSound = 'Needs human observation; counters do not prove receiver playback.'
        journalUnchanged = ((JournalHash) -eq $journalBefore)
        maxPrivateBytes = ($samples | Measure-Object -Property privateBytes -Maximum).Maximum
        maxWorkingBytes = ($samples | Measure-Object -Property workingBytes -Maximum).Maximum
        finalMetrics = $result.metrics; error = $result.error
    }
    $summary | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $outputPath 'summary.json') -Encoding UTF8
    $summary | ConvertTo-Json -Depth 6
    if (-not $summary.senderCompletedDuration -or -not $summary.journalUnchanged) { throw 'Receiver acceptance did not complete; inspect the saved report.' }
} finally {
    if (-not $process.HasExited) {
        [IO.File]::WriteAllText($stopPath, '')
        if (-not $process.WaitForExit(15000)) {
            Write-Warning "Test PID $($process.Id) has not stopped. Inspect it and use AirWind display recovery before further extension tests."
        }
    }
    $process.Dispose()
}
