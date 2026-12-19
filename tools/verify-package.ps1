param(
    [Parameter(Mandatory, ParameterSetName='Directory')][string]$Path,
    [Parameter(Mandatory, ParameterSetName='Archive')][string]$ArchivePath
)
$ErrorActionPreference = 'Stop'
$expectedFiles = @(Get-Content -LiteralPath (Join-Path $PSScriptRoot 'package-files.txt'))
if ($PSCmdlet.ParameterSetName -eq 'Archive') {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $ArchivePath).Path)
    try {
        $expectedNames = @($expectedFiles | ForEach-Object { "AirWind/$_" })
        $seen = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        $actualFiles = @(foreach ($entry in $archive.Entries) {
            $name = $entry.FullName
            if (-not $seen.Add($name)) { throw "Duplicate ZIP entry: $name" }
            if ($name.EndsWith('/')) {
                if ($entry.Length -ne 0 -or -not ($expectedNames | Where-Object { $_.StartsWith($name, [StringComparison]::Ordinal) })) {
                    throw "Unexpected ZIP directory: $name"
                }
            } else { $name }
        })
        if (Compare-Object $expectedNames $actualFiles -CaseSensitive) { throw 'ZIP allowlist mismatch.' }
    } finally { $archive.Dispose() }
    Write-Output "Verified ZIP allowlist ($($actualFiles.Count) files)."
    return
}
$verifiedRoot = (Resolve-Path -LiteralPath $Path).Path
# Latin-1 maps each byte one-to-one for a binary substring check on PowerShell 5 and 7.
$binary = [Text.Encoding]::GetEncoding(28591)
$embedded = [IO.File]::ReadAllText((Join-Path $verifiedRoot 'AirWind.exe'), $binary)
$noticeBytes = [IO.File]::ReadAllBytes((Join-Path $verifiedRoot 'THIRD_PARTY_NOTICES.txt'))
if (!$noticeBytes.Length -or !$embedded.Contains($binary.GetString($noticeBytes))) {
    throw 'Embedded and packaged notices differ. Rebuild with the correct target notices.'
}
$actualFiles = @(Get-ChildItem -LiteralPath $verifiedRoot -Recurse -Force -File | ForEach-Object { $_.FullName.Substring($verifiedRoot.Length + 1).Replace('\','/') })
if (Compare-Object $expectedFiles $actualFiles -CaseSensitive) { throw 'Package allowlist mismatch; do not distribute.' }
$manifest = Get-Content -LiteralPath (Join-Path $verifiedRoot 'AIRWIND-PACKAGE.json') -Raw | ConvertFrom-Json
if ($manifest.ffmpegBundled -ne $false -or $manifest.architecture -ne 'windows-x64') { throw 'Invalid package manifest.' }
$signature = Get-AuthenticodeSignature -LiteralPath (Join-Path $verifiedRoot 'AirWind.exe')
if ($signature.Status -ne 'NotSigned') {
    throw "Unacceptable EXE signature: $($signature.Status)"
}
if ($manifest.signatureStatus -ne $signature.Status.ToString()) { throw 'Signature status does not match manifest.' }
$imports = @(& (Join-Path $PSScriptRoot 'get-pe-imports.ps1') -Path (Join-Path $verifiedRoot 'AirWind.exe'))
if ($imports | Where-Object { $_ -match '^(VCRUNTIME|MSVCP|CONCRT|VCOMP)\d.*\.dll$' }) {
    throw 'Portable EXE still requires an external Visual C++ runtime DLL. Rebuild using the repository static-CRT configuration.'
}
foreach ($entry in @{
    'mttvdd.cat'='08a0093fc9b2e32b287a6f8a77ca4de0a31830d29fc33d2b13a918dc859468f6'
    'MttVDD.dll'='c9ca837f57a98fbd43bc416a7f535a95843626e7759eaf85cf0cd7ce334dbb05'
    'MttVDD.inf'='550d211fe481e74dfe3f9d724ed78be48b3a9113405965d683d9373e8d672f5d'
}.GetEnumerator()) {
    $file = Join-Path $verifiedRoot "third_party/vdd/driver/VirtualDisplayDriver/$($entry.Key)"
    if ((Get-FileHash -LiteralPath $file).Hash -ne $entry.Value) { throw "Driver hash mismatch: $($entry.Key)" }
}
$catalog = Get-AuthenticodeSignature -LiteralPath (Join-Path $verifiedRoot 'third_party/vdd/driver/VirtualDisplayDriver/mttvdd.cat')
if ($catalog.Status -ne 'Valid') { throw 'Driver catalog signature is not valid on this system.' }
Write-Output "Verified $($actualFiles.Count) files; EXE signature: $($signature.Status); VDD catalog: $($catalog.Status)."
