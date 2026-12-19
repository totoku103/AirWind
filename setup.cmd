@echo off
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File setup-native.ps1
if errorlevel 1 exit /b 1
echo Ready. Run start.cmd.
