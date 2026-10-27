@echo off
setlocal EnableExtensions
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0cleanup-project.ps1" %*
set "CLEANUP_EXIT_CODE=%ERRORLEVEL%"
if "%~1"=="" if not defined CI (
  echo.
  pause
)
exit /b %CLEANUP_EXIT_CODE%
