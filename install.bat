@echo off
setlocal enabledelayedexpansion
title Payload Setup

echo ============================================
echo   Payload - Antigravity Token Monitor Setup
echo ============================================
echo.

set "APP_DIR=%~dp0"
if "%APP_DIR:~-1%"=="\" set "APP_DIR=%APP_DIR:~0,-1%"

:: 1. Locate Node.js (v22+ required for built-in node:sqlite)
set "NODE_EXE="
for /f "delims=" %%i in ('where node.exe 2^>nul') do (
  if not defined NODE_EXE set "NODE_EXE=%%i"
)
if not defined NODE_EXE if exist "C:\Program Files\nodejs\node.exe" set "NODE_EXE=C:\Program Files\nodejs\node.exe"

if not defined NODE_EXE (
  echo Node.js was not found on this PC.
  where winget >nul 2>&1
  if %errorlevel%==0 (
    echo Installing Node.js LTS via winget...
    winget install -e --id OpenJS.NodeJS.LTS --accept-package-agreements --accept-source-agreements
    if exist "C:\Program Files\nodejs\node.exe" set "NODE_EXE=C:\Program Files\nodejs\node.exe"
  )
)

if not defined NODE_EXE (
  echo.
  echo [ERROR] Please install Node.js v22+ from https://nodejs.org/ and run install.bat again.
  pause
  exit /b 1
)

for /f "tokens=1 delims=." %%v in ('call "%NODE_EXE%" -p "process.versions.node"') do set "NODE_MAJOR=%%v"
if !NODE_MAJOR! LSS 22 (
  echo [WARNING] Node.js v22 or newer is required ^(found v!NODE_MAJOR!^).
  echo Updating Node.js LTS via winget...
  winget install -e --id OpenJS.NodeJS.LTS --accept-package-agreements --accept-source-agreements
)

echo [1/5] Using Node.js: "%NODE_EXE%"

:: 2. Stop any existing Payload server on port 47821
for /f "tokens=5" %%a in ('netstat -ano ^| findstr :47821 ^| findstr LISTENING 2^>nul') do (
  taskkill /F /PID %%a >nul 2>&1
)

:: 3. Generate portable silent background launcher
echo [2/5] Creating silent background launcher...
(
  echo Set WshShell = CreateObject^("WScript.Shell"^)
  echo WshShell.CurrentDirectory = "%APP_DIR%"
  echo WshShell.Run """%NODE_EXE%"" server.js", 0, False
) > "%APP_DIR%\start-silent.vbs"

:: 4. Generate smart launcher (auto-starts server if stopped, then opens app window)
echo [3/5] Creating smart Payload launcher...
(
  echo Set WshShell = CreateObject^("WScript.Shell"^)
  echo Set objHTTP = CreateObject^("MSXML2.ServerXMLHTTP.6.0"^)
  echo On Error Resume Next
  echo objHTTP.Open "GET", "http://127.0.0.1:47821/api/health", False
  echo objHTTP.Send
  echo If Err.Number ^<^> 0 Or objHTTP.Status ^<^> 200 Then
  echo   Err.Clear
  echo   WshShell.CurrentDirectory = "%APP_DIR%"
  echo   WshShell.Run """%NODE_EXE%"" server.js", 0, False
  echo   WScript.Sleep 700
  echo End If
  echo url = "http://127.0.0.1:47821"
  echo launched = False
  echo progId = WshShell.RegRead^("HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice\ProgId"^)
  echo If Err.Number = 0 And Len^(progId^) ^> 0 Then
  echo   cmd = WshShell.RegRead^("HKCR\" ^& progId ^& "\shell\open\command\"^)
  echo   If Err.Number = 0 And Len^(cmd^) ^> 0 Then
  echo     exePath = ""
  echo     cmd = Trim^(cmd^)
  echo     If Left^(cmd, 1^) = """" Then
  echo       q2 = InStr^(2, cmd, """"^)
  echo       If q2 ^> 2 Then exePath = Mid^(cmd, 2, q2 - 2^)
  echo     Else
  echo       sp = InStr^(1, cmd, " "^)
  echo       If sp ^> 1 Then exePath = Left^(cmd, sp - 1^) Else exePath = cmd
  echo     End If
  echo     If Len^(exePath^) ^> 0 Then
  echo       exeLower = LCase^(exePath^)
  echo       If InStr^(exeLower, "chrome.exe"^) ^> 0 Or InStr^(exeLower, "msedge.exe"^) ^> 0 Or InStr^(exeLower, "brave.exe"^) ^> 0 Or InStr^(exeLower, "vivaldi.exe"^) ^> 0 Or InStr^(exeLower, "opera.exe"^) ^> 0 Or InStr^(exeLower, "arc.exe"^) ^> 0 Then
  echo         WshShell.Run """" ^& exePath ^& """ --app=" ^& url, 1, False
  echo         launched = True
  echo       End If
  echo     End If
  echo   End If
  echo End If
  echo If Not launched Then
  echo   Err.Clear
  echo   WshShell.Run "cmd /c start """" " ^& url, 0, False
  echo End If
  echo On Error GoTo 0
) > "%APP_DIR%\launch-payload.vbs"

:: 5. Register Windows Startup entry (no admin needed)
echo [4/5] Enabling auto-start on Windows login...
set "STARTUP_DIR=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup"
copy /Y "%APP_DIR%\start-silent.vbs" "%STARTUP_DIR%\Payload.vbs" >nul

:: 6. Launch Payload now
echo [5/5] Launching Payload...
wscript.exe "%APP_DIR%\launch-payload.vbs"

echo.
echo Done. Payload is running at http://127.0.0.1:47821
echo Tip: Double-click launch-payload.vbs anytime to auto-start the server and open Payload.
echo.
pause
