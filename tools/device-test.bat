@echo off
chcp 65001 >nul
setlocal
if "%~1"=="" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0device-test.ps1"
) else (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0device-test.ps1" -ModId "%~1"
)
echo.
pause
