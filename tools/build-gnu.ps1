param([Parameter(Mandatory)][string]$LlvmMingwRoot)
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-gnu'
$cargo = Join-Path $env:USERPROFILE '.cargo/bin/cargo.exe'
$rustc = Join-Path $env:USERPROFILE '.cargo/bin/rustc.exe'
$llvm = Join-Path (Resolve-Path -LiteralPath $LlvmMingwRoot).Path 'bin'
$sysroot = & $rustc --print sysroot
$lib = Join-Path $sysroot "lib/rustlib/$target/lib/self-contained"
$helpers = Join-Path $PSScriptRoot '../native/target/gnu-tools'
$oldPath, $oldWindres, $oldAr = $env:Path, $env:WINDRES, $env:AR
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Remap Rust source paths in dependencies as well as the application.
    $root = (Resolve-Path -LiteralPath "$PSScriptRoot/..").Path
    $flagsForTarget = @()
    if ($oldFlags) { $flagsForTarget += $oldFlags }
    elseif ($env:RUSTFLAGS) { $flagsForTarget += $env:RUSTFLAGS -split '\s+' }
    $flagsForTarget += "--remap-path-prefix=$env:USERPROFILE=/home/builder"
    $flagsForTarget += "--remap-path-prefix=$root=/src/AirWind"
    $env:CARGO_ENCODED_RUSTFLAGS = $flagsForTarget -join [char]31
    # Isolate dlltool so the LLVM GCC aliases do not replace Rust's host linker.
    New-Item -ItemType Directory -Force -Path $helpers | Out-Null
    $helpers = (Resolve-Path -LiteralPath $helpers).Path
    Copy-Item -Path "$llvm/dlltool.exe","$llvm/llvm-dlltool.exe","$llvm/*.dll","$lib/libgcc*.a" -Destination $helpers -Force
    $env:Path = "$helpers;$env:Path"
    $env:WINDRES = Join-Path $llvm 'windres.exe'
    $env:AR = Join-Path $llvm 'ar.exe'
    $linker = Join-Path $llvm 'x86_64-w64-mingw32-clang.exe'
    $common = @('--locked','--target',$target,'--manifest-path','native/Cargo.toml')
    $flags = @("-Clinker=$linker","-Lnative=$helpers")
    & $cargo fmt --manifest-path native/Cargo.toml -- --check
    if ($LASTEXITCODE) { throw 'Rust formatting check failed.' }
    # The UI embeds this exact target-specific file at compile time.
    & "$PSScriptRoot/collect-notices.ps1" -LlvmMingwRoot $LlvmMingwRoot
    $messages = & $cargo rustc @common --tests --message-format=json-render-diagnostics -- @flags
    if ($LASTEXITCODE) { throw 'Test build failed.' }
    $tests = @($messages | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.executable -and $_.profile.test })
    if (!$tests.Count) { throw 'No test executable produced.' }
    foreach ($test in $tests) {
        & $test.executable
        if ($LASTEXITCODE) { throw 'Rust tests failed.' }
    }
    & $cargo rustc @common --release -- @flags
    if ($LASTEXITCODE) { throw 'GNU release build failed.' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:Path, $env:WINDRES, $env:AR = $oldPath, $oldWindres, $oldAr
}
