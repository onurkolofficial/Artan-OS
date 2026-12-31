@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

REM Prefer native Python 3 runner when available (handles both --validate-only and -ValidateOnly flags).
py -3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    py -3 "%SCRIPT_DIR%build-github-repo.py" %*
    exit /b %ERRORLEVEL%
)

python -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    python "%SCRIPT_DIR%build-github-repo.py" %*
    exit /b %ERRORLEVEL%
)

REM Zero-Python fallback: translate GNU flags and invoke PowerShell build-github-repo.ps1 (.NET).
set "PS_ARGS="
:parse_args
if "%~1"=="" goto run_ps
set "ARG=%~1"
if /I "%ARG%"=="--store-dir"     (set "ARG=-StoreDir")     else ^
if /I "%ARG%"=="--out-dir"       (set "ARG=-OutDir")       else ^
if /I "%ARG%"=="--repo"          (set "ARG=-Repo")         else ^
if /I "%ARG%"=="--sync-apps-dir" (set "ARG=-SyncAppsDir")  else ^
if /I "%ARG%"=="--release-tag"   (set "ARG=-ReleaseTag")   else ^
if /I "%ARG%"=="--developer"     (set "ARG=-Developer")    else ^
if /I "%ARG%"=="--validate-only" (set "ARG=-ValidateOnly") else ^
if /I "%ARG%"=="--help"          goto show_help
set "PS_ARGS=%PS_ARGS% %ARG%"
shift
goto parse_args

:run_ps
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT_DIR%build-github-repo.ps1" %PS_ARGS%
exit /b %ERRORLEVEL%

:show_help
echo Usage: scripts\build-github-repo.bat [options]
echo.
echo Options:
echo   --store-dir     / -StoreDir     Input store registry directory (default: store)
echo   --out-dir       / -OutDir       Output static site directory (default: dist\gh-pages)
echo   --repo          / -Repo         GitHub owner/repo slug (default: onurkolofficial/Artan-OS)
echo   --sync-apps-dir / -SyncAppsDir  Sync built *.artapp packages into store\apps.json
echo   --release-tag   / -ReleaseTag   GitHub Release tag used with --sync-apps-dir
echo   --developer     / -Developer    Default developer handle (default: artan)
echo   --validate-only / -ValidateOnly Validate registries without emitting static site
exit /b 0
