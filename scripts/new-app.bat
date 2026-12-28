@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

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

echo [Artan SDK] ERROR: Python 3.8+ is required to run scripts\new-app.bat.
exit /b 1
