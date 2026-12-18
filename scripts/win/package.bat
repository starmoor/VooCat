@echo off
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0package.ps1"
if errorlevel 1 (
  echo.
  echo Packaging failed. Check the messages above.
)
echo.
pause
