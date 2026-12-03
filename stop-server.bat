@echo off
for /f "tokens=5" %%a in ('netstat -ano ^| findstr :47821 ^| findstr LISTENING') do (
  taskkill /F /PID %%a >nul 2>&1
)
echo Antigravity Token Dashboard stopped.
