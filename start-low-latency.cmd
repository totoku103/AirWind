@echo off
cd /d "%~dp0"
if not exist "native\target\x86_64-pc-windows-msvc\release\airwind-native.exe" (
  echo Build first: cargo build --locked --release --target x86_64-pc-windows-msvc --manifest-path native/Cargo.toml
  pause
  exit /b 1
)
start "AirWind" "native\target\x86_64-pc-windows-msvc\release\airwind-native.exe"
