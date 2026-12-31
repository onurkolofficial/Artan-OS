@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

REM Prefer native Python 3 runner when available (handles both --layout and -Layout flags).
py -3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    py -3 "%SCRIPT_DIR%new-app.py" %*
    exit /b %ERRORLEVEL%
)

python -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    python "%SCRIPT_DIR%new-app.py" %*
    exit /b %ERRORLEVEL%
)

REM Zero-Python fallback: translate GNU flags and invoke PowerShell new-app.ps1 (.NET).
if "%~1"=="" goto show_help
set "PS_ARGS="
:parse_args
if "%~1"=="" goto run_ps
set "ARG=%~1"
if /I "%ARG%"=="--layout"   (set "ARG=-Layout")   else ^
if /I "%ARG%"=="--id"       (set "ARG=-Id")       else ^
if /I "%ARG%"=="--title"    (set "ARG=-Title")    else ^
if /I "%ARG%"=="--category" (set "ARG=-Category") else ^
if /I "%ARG%"=="--author"   (set "ARG=-Author")   else ^
if /I "%ARG%"=="--out-dir"  (set "ARG=-OutDir")   else ^
if /I "%ARG%"=="--force"    (set "ARG=-Force")    else ^
if /I "%ARG%"=="--help"     goto show_help
set "PS_ARGS=%PS_ARGS% %ARG%"
shift
goto parse_args

:run_ps
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT_DIR%new-app.ps1" %PS_ARGS%
exit /b %ERRORLEVEL%

:show_help
echo Usage: scripts\new-app.bat ^<name^> [options]
echo.
echo Options:
echo   --layout   / -Layout    csd (default), tabs, sidebar, split, or cli
echo   --id       / -Id        Reverse-DNS app id (default: com.example.^<slug^>)
echo   --title    / -Title     Display title
echo   --category / -Category  App category (default: Utilities)
echo   --author   / -Author    Author name (default: Artan Developer)
echo   --out-dir  / -OutDir    Parent output directory (default: apps)
echo   --force    / -Force     Overwrite target directory if it exists
exit /b 0
