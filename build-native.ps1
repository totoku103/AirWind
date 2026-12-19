$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$rustCargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path -LiteralPath $rustCargo)) { throw 'Install Rust from https://rustup.rs first.' }
& "$PSScriptRoot\tools\collect-notices.ps1"
& $rustCargo fmt --manifest-path native/Cargo.toml -- --check
if ($LASTEXITCODE -ne 0) { throw 'Rust formatting check failed.' }
& $rustCargo test --locked --target x86_64-pc-windows-msvc --manifest-path native/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed.' }
& $rustCargo build --locked --release --target x86_64-pc-windows-msvc --manifest-path native/Cargo.toml --target-dir native/target-theme
if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
# Preserve the public script output path while Cargo separates host build tools
# from the explicit x64 target and its static C runtime.
$nativeOutput = 'native/target-theme/release/airwind-native.exe'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $nativeOutput) | Out-Null
Copy-Item -LiteralPath 'native/target-theme/x86_64-pc-windows-msvc/release/airwind-native.exe' -Destination $nativeOutput
Write-Output 'Built native\target-theme\release\airwind-native.exe. No Python environment is required.'
