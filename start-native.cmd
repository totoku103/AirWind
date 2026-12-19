@echo off
setlocal
cd /d "%~dp0"
set "app=native\target-theme\release\airwind-native.exe"
if not exist "%app%" set "app=native\target\x86_64-pc-windows-gnu\release\airwind-native.exe"
if not exist "%app%" (
  echo Build the Rust app first: powershell -File build-native.ps1
  pause
  exit /b 1
)
start "AirWind" "%app%"
