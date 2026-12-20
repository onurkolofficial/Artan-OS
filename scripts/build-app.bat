@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

REM Prefer native Python 3 runner when available (handles both --release and -Release flags).
py -3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    py -3 "%SCRIPT_DIR%build-app.py" %*
    exit /b %ERRORLEVEL%
)

python -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    python "%SCRIPT_DIR%build-app.py" %*
    exit /b %ERRORLEVEL%
)

REM Zero-Python fallback: translate common GNU flags and invoke PowerShell build-app.ps1.
if "%~1"=="" goto show_help
set "PS_ARGS="
:parse_args
if "%~1"=="" goto run_ps
set "ARG=%~1"
if /I "%ARG%"=="--release"   (set "ARG=-Release")   else ^
if /I "%ARG%"=="--installer" (set "ARG=-Installer") else ^
if /I "%ARG%"=="--out-dir"   (set "ARG=-OutDir")    else ^
if /I "%ARG%"=="--help"      goto show_help
set "PS_ARGS=%PS_ARGS% %ARG%"
shift
goto parse_args

:run_ps
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT_DIR%build-app.ps1" %PS_ARGS%
exit /b %ERRORLEVEL%

:show_help
echo Usage: scripts\build-app.bat ^<app-dir^> [options]
echo.
echo Example:
echo   scripts\build-app.bat apps\artan_calculator --release --installer --out-dir build\apps
exit /b 0
