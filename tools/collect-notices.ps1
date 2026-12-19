param([string]$LlvmMingwRoot)
$target = if ($LlvmMingwRoot) { 'x86_64-pc-windows-gnu' } else { 'x86_64-pc-windows-msvc' }
$ErrorActionPreference = 'Stop'
$noticesRoot = Split-Path -Parent $PSScriptRoot
$noticesCargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
$noticesMetadata = & $noticesCargo metadata --locked --manifest-path (Join-Path $noticesRoot 'native/Cargo.toml') --format-version 1 --filter-platform $target | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cannot collect dependency metadata.' }
$noticesText = [System.Text.StringBuilder]::new()
[void]$noticesText.AppendLine("AirWind $([char]0x2014) Third-party notices`nWindows Rust dependencies, bundled VDD, and separately downloaded FFmpeg.`nCopyright and license texts remain those of their respective authors.")
if ($LlvmMingwRoot) {
    [void]$noticesText.AppendLine("`n=== Windows x64 GNU runtime ===`nBuilt with Rust and LLVM-MinGW. Windows system libraries are provided by Windows.")
    $runtime = Join-Path $LlvmMingwRoot 'x86_64-w64-mingw32/share/mingw32'
    foreach ($name in 'COPYING','COPYING.MinGW-w64.txt','COPYING.MinGW-w64-runtime.txt','COPYING.winpthreads.txt','COPYING.winstorecompat.txt') {
        [void]$noticesText.AppendLine("`n--- $name ---")
        [void]$noticesText.AppendLine([IO.File]::ReadAllText((Join-Path $runtime $name)))
    }
} else {
    [void]$noticesText.AppendLine("`n=== Microsoft C/C++ runtime ===`nThe Windows x64 executable links the Microsoft C/C++ runtime statically from the installed Visual C++ Build Tools. Microsoft runtime code remains subject to the applicable Microsoft Software License Terms; AirWind does not relicense it as open source. Runtime security updates require rebuilding and distributing an updated AirWind executable.`nRedistribution information: https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files`nLicense directory: https://visualstudio.microsoft.com/license-terms/")
}
$noticesPackages = [System.Collections.Generic.SortedDictionary[string,object]]::new([StringComparer]::Ordinal)
foreach ($noticesPackage in $noticesMetadata.packages) {
    if ($noticesPackage.name -eq 'epaint_default_fonts') {
        throw 'AirWind uses installed Windows fonts. Disable the egui default_fonts feature before packaging.'
    }
    $noticesPackages.Add("$($noticesPackage.name) $($noticesPackage.version)", $noticesPackage)
}
foreach ($noticesPackage in $noticesPackages.Values) {
    if ($noticesPackage.name -eq 'airwind-native') { continue }
    [void]$noticesText.AppendLine("`n=== $($noticesPackage.name) $($noticesPackage.version) ===`nLicense: $($noticesPackage.license)`nProject: $($noticesPackage.repository)")
    if ($noticesPackage.name -eq 'self_cell') {
        if ($noticesPackage.license -ne 'Apache-2.0 OR GPL-2.0-only') { throw 'Review the changed self_cell license before distribution.' }
        [void]$noticesText.AppendLine('AirWind uses self_cell under the Apache-2.0 option. The alternative GPL text is retained as upstream license material; it is not the selected license for this dependency.')
    }
    $noticesDirectory = Split-Path -Parent $noticesPackage.manifest_path
    [string[]]$noticesFiles = @(Get-ChildItem -LiteralPath $noticesDirectory -Recurse -File | Where-Object {
        $_.Name -match '(?i)(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'
    } | ForEach-Object { $_.FullName })
    [array]::Sort($noticesFiles, [StringComparer]::Ordinal)
    $noticesOverride = Join-Path $noticesRoot "third_party/rust-license-overrides/$($noticesPackage.name)-$($noticesPackage.version)"
    if (Test-Path -LiteralPath $noticesOverride) {
        [string[]]$overrideFiles = @(Get-ChildItem -LiteralPath $noticesOverride -File | ForEach-Object { $_.FullName })
        [array]::Sort($overrideFiles, [StringComparer]::Ordinal)
        $noticesFiles += $overrideFiles
    }
    if (-not $noticesFiles.Count) { throw "No license text found for $($noticesPackage.name)." }
    foreach ($noticesFile in $noticesFiles) {
        [void]$noticesText.AppendLine("`n--- $([IO.Path]::GetFileName($noticesFile)) ---")
        [void]$noticesText.AppendLine([System.IO.File]::ReadAllText($noticesFile))
    }
}
foreach ($noticesFile in @('third_party/vdd/LICENSE','third_party/vdd/NOTICE.md','third_party/protocol-reference/LICENSE-pyatv.md','third_party/protocol-reference/LICENSE-AirSpan.txt','third_party/ffmpeg/COPYING.GPLv3','third_party/ffmpeg/NOTICE.md')) {
    [void]$noticesText.AppendLine("`n=== $noticesFile ===")
    [void]$noticesText.AppendLine([System.IO.File]::ReadAllText((Join-Path $noticesRoot $noticesFile)))
}
$noticesLf = $noticesText.ToString().Replace("`r`n", "`n")
$noticesOutput = [regex]::Replace($noticesLf, '[\t ]+$', '', [System.Text.RegularExpressions.RegexOptions]::Multiline).TrimEnd() + "`n"
$noticePath = if ($LlvmMingwRoot) { 'native/target/x86_64-pc-windows-gnu/release/THIRD_PARTY_NOTICES.txt' } else { 'THIRD_PARTY_NOTICES.txt' }
$noticePath = Join-Path $noticesRoot $noticePath
[void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($noticePath))
[System.IO.File]::WriteAllText($noticePath, $noticesOutput, [System.Text.UTF8Encoding]::new($false))
Write-Output "Collected notices for $($noticesMetadata.packages.Count - 1) Rust packages and bundled components."
