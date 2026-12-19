param(
    [string]$LlvmMingwRoot
)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
if ($LlvmMingwRoot) {
    & "$PSScriptRoot/tools/build-gnu.ps1" -LlvmMingwRoot $LlvmMingwRoot
    $releaseDir = 'native/target/x86_64-pc-windows-gnu/release'
    $noticeFile = "$releaseDir/THIRD_PARTY_NOTICES.txt"
} else {
    & "$PSScriptRoot\build-native.ps1"
    $releaseDir = 'native/target-theme/release'
    $noticeFile = 'THIRD_PARTY_NOTICES.txt'
}
$packageVersion = (& (Join-Path $env:USERPROFILE '.cargo/bin/cargo.exe') metadata --offline --locked --manifest-path native/Cargo.toml --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
if ($LASTEXITCODE -ne 0) { throw 'Cannot read version.' }
$packageParent = Join-Path $PSScriptRoot "dist/$packageVersion"
$packageZip = Join-Path $packageParent "AirWind-v$packageVersion-windows-x64.zip"
if (Test-Path -LiteralPath $packageZip) { throw "Archive already exists: $packageZip. Preserve it and select a new version or move it aside explicitly." }
$packageStaging = Join-Path $packageParent ("stage-" + [guid]::NewGuid().ToString('N'))
$packageRoot = Join-Path $packageParent 'AirWind'
New-Item -ItemType Directory -Force -Path $packageStaging | Out-Null
$packageFiles = [ordered]@{
    "$releaseDir/airwind-native.exe" = 'AirWind.exe'
    $noticeFile = 'THIRD_PARTY_NOTICES.txt'
    'LICENSE.txt' = 'LICENSE.txt'
    'docs/DISTRIBUTION-README.txt' = 'README.txt'
    'third_party/ffmpeg/NOTICE.md' = 'third_party/ffmpeg/NOTICE.md'
    'third_party/ffmpeg/COPYING.GPLv3' = 'third_party/ffmpeg/COPYING.GPLv3'
    'third_party/protocol-reference/LICENSE-pyatv.md' = 'third_party/protocol-reference/LICENSE-pyatv.md'
    'third_party/protocol-reference/LICENSE-AirSpan.txt' = 'third_party/protocol-reference/LICENSE-AirSpan.txt'
    'third_party/vdd/LICENSE' = 'third_party/vdd/LICENSE'
    'third_party/vdd/NOTICE.md' = 'third_party/vdd/NOTICE.md'
    'third_party/vdd/driver/VirtualDisplayDriver/MttVDD.dll' = 'third_party/vdd/driver/VirtualDisplayDriver/MttVDD.dll'
    'third_party/vdd/driver/VirtualDisplayDriver/MttVDD.inf' = 'third_party/vdd/driver/VirtualDisplayDriver/MttVDD.inf'
    'third_party/vdd/driver/VirtualDisplayDriver/mttvdd.cat' = 'third_party/vdd/driver/VirtualDisplayDriver/mttvdd.cat'
    'third_party/vdd/driver/VirtualDisplayDriver/vdd_settings.xml' = 'third_party/vdd/driver/VirtualDisplayDriver/vdd_settings.xml'
}
foreach ($source in $packageFiles.Keys) {
    $destination = Join-Path $packageStaging $packageFiles[$source]
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $source) -Destination $destination
}
$packageSignature = Get-AuthenticodeSignature -LiteralPath (Join-Path $packageStaging 'AirWind.exe')
if ($packageSignature.Status -ne 'NotSigned') { throw 'Expected an unsigned AirWind executable.' }
@{ name = 'AirWind'; version = $packageVersion; architecture = 'windows-x64'; ffmpegBundled = $false; signatureStatus = $packageSignature.Status.ToString() } |
    ConvertTo-Json | Set-Content -LiteralPath (Join-Path $packageStaging 'AIRWIND-PACKAGE.json') -Encoding utf8
& "$PSScriptRoot\tools\verify-package.ps1" -Path $packageStaging
if (Test-Path -LiteralPath $packageRoot) {
    Rename-Item -LiteralPath $packageRoot -NewName ("AirWind-previous-" + [guid]::NewGuid().ToString('N'))
}
Rename-Item -LiteralPath $packageStaging -NewName 'AirWind'
$pendingZip = Join-Path $packageParent ("candidate-" + [guid]::NewGuid().ToString('N') + '.zip')
try {
    Add-Type -AssemblyName System.IO.Compression,System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::Open($pendingZip, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tools/package-files.txt'))) {
            $source = Join-Path $packageRoot $name
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $source, "AirWind/$name", [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $archive.Dispose() }
    & "$PSScriptRoot\tools\verify-package.ps1" -ArchivePath $pendingZip
    [IO.File]::Move($pendingZip, $packageZip)
} finally {
    if (Test-Path -LiteralPath $pendingZip) { Remove-Item -LiteralPath $pendingZip }
}
$packageHash = (Get-FileHash -LiteralPath $packageZip -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $packageParent 'SHA256SUMS.txt'), "$packageHash  $([IO.Path]::GetFileName($packageZip))`n", [Text.UTF8Encoding]::new($false))
Write-Output "Built $packageRoot. FFmpeg is not bundled; internet is required on first launch."
& "$PSScriptRoot/tools/update-current.ps1" -Package $packageRoot
