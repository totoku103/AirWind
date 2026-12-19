param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $Package).Path
$parent = Join-Path $PSScriptRoot '../dist/current'
[void][IO.Directory]::CreateDirectory($parent)
$parent = (Resolve-Path -LiteralPath $parent).Path
$current = Join-Path $parent 'AirWind'
$exe = Join-Path $current 'AirWind.exe'
if (Get-Process -Name AirWind -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
    throw 'Exit AirWind from the tray before updating the current build.'
}
$token = [guid]::NewGuid().ToString('N')
$stage = Join-Path $parent "stage-$token"
$backup = Join-Path $parent "previous-$token"
if ($source -eq $current) { throw 'Select a versioned package.' }
Copy-Item -LiteralPath $source -Destination $stage -Recurse
& "$PSScriptRoot/verify-package.ps1" -Path $stage
if (Test-Path -LiteralPath $current) {
    if (!(Test-Path -LiteralPath "$current/AIRWIND-PACKAGE.json")) { throw 'Unknown current directory.' }
    [IO.Directory]::Move($current, $backup)
}
try {
    [IO.Directory]::Move($stage, $current)
} catch {
    if ((Test-Path -LiteralPath $backup) -and !(Test-Path -LiteralPath $current)) {
        [IO.Directory]::Move($backup, $current)
    }
    throw
}
Write-Output "Current executable: $exe"
