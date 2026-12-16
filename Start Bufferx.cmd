@echo off
setlocal
set "ROOT=%~dp0"
set "FBX="
if exist "%ROOT%fbx.exe" set "FBX=%ROOT%fbx.exe"
if not defined FBX if exist "%ROOT%target\release\fbx.exe" set "FBX=%ROOT%target\release\fbx.exe"
if not defined FBX (
  echo.
  echo Bufferx is not built yet.
  echo Use the unzipped Bufferx folder, or build once on this PC.
  echo.
  pause
  exit /b 1
)
start "" /D "%ROOT%" "%FBX%"
exit /b 0
