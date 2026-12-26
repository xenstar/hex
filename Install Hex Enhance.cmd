@echo off
setlocal
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install-windows-enhance.ps1" -Version "3.9.1-enhance.2"
if errorlevel 1 (
  echo.
  echo Hex Enhance install failed.
  pause
  exit /b 1
)
echo.
echo Hex Enhance is installed. Open it from the Start Menu.
pause
