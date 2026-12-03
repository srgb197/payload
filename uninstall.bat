@echo off
title Uninstall Payload

echo Stopping Payload background server...
for /f "tokens=5" %%a in ('netstat -ano ^| findstr :47821 ^| findstr LISTENING 2^>nul') do (
  taskkill /F /PID %%a >nul 2>&1
)

set "STARTUP_FILE=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Payload.vbs"
if exist "%STARTUP_FILE%" (
  del /F /Q "%STARTUP_FILE%"
  echo Removed Windows Startup entry.
)

set "OLD_STARTUP=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\AntigravityTokenDashboard.vbs"
if exist "%OLD_STARTUP%" (
  del /F /Q "%OLD_STARTUP%"
)

echo Payload has been stopped and removed from Windows Startup.
pause
