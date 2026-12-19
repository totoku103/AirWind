$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
& "$PSScriptRoot\build-native.ps1"
$setupReport = Join-Path ([IO.Path]::GetTempPath()) ("AirWind-setup-" + [guid]::NewGuid().ToString('N') + '.json')
$setupProcess = Start-Process -FilePath (Join-Path $PSScriptRoot 'native/target-theme/release/airwind-native.exe') -WindowStyle Hidden -ArgumentList @('--prepare-components', '--report', ('"' + $setupReport + '"')) -PassThru
if (-not $setupProcess.WaitForExit(190000)) { throw "Component setup did not finish; check $setupReport." }
$setupResult = Get-Content -LiteralPath $setupReport -Raw | ConvertFrom-Json
if ($setupProcess.ExitCode -ne 0 -or -not $setupResult.ok) { throw "Component setup failed: $($setupResult.error)" }
Remove-Item -LiteralPath $setupReport
Write-Output 'The same pinned, verified FFmpeg component used by release builds is ready.'
