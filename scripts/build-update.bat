@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

REM Prefer native Python 3 runner when available (handles both --version and -Version flags).
py -3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    py -3 "%SCRIPT_DIR%build-update.py" %*
    exit /b %ERRORLEVEL%
)

python -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    python "%SCRIPT_DIR%build-update.py" %*
    exit /b %ERRORLEVEL%
)

REM Zero-Python fallback: translate GNU flags and invoke PowerShell build-update.ps1 (.NET).
if "%~1"=="" goto show_help
set "PS_ARGS="
set "ADD_FILES="
set "ADD_EFIS="
set "DEL_FILES="
:parse_args
if "%~1"=="" goto run_ps
set "ARG=%~1"
if /I "%ARG%"=="--help" goto show_help
if /I "%ARG%"=="-h"     goto show_help
if /I "%ARG%"=="--add-file"    (call :append_list ADD_FILES "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="-AddFile"      (call :append_list ADD_FILES "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="--add-efi"     (call :append_list ADD_EFIS  "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="-AddEfi"       (call :append_list ADD_EFIS  "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="--delete-file" (call :append_list DEL_FILES "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="-DeleteFile"   (call :append_list DEL_FILES "%~2" & shift & shift & goto parse_args)
if /I "%ARG%"=="--version"            (set "ARG=-Version")          else ^
if /I "%ARG%"=="--min-version"        (set "ARG=-MinVersion")       else ^
if /I "%ARG%"=="--channel"            (set "ARG=-Channel")          else ^
if /I "%ARG%"=="--summary"            (set "ARG=-Summary")          else ^
if /I "%ARG%"=="--notes"              (set "ARG=-Notes")            else ^
if /I "%ARG%"=="--from-build"         (set "ARG=-FromBuild")        else ^
if /I "%ARG%"=="--include-kernel"     (set "ARG=-IncludeKernel")    else ^
if /I "%ARG%"=="--package-url-prefix" (set "ARG=-PackageUrlPrefix") else ^
if /I "%ARG%"=="--package-url"        (set "ARG=-PackageUrl")       else ^
if /I "%ARG%"=="--github-release-tag" (set "ARG=-GitHubReleaseTag") else ^
if /I "%ARG%"=="--github-repo"        (set "ARG=-GitHubRepo")       else ^
if /I "%ARG%"=="--key"                (set "ARG=-Key")              else ^
if /I "%ARG%"=="--unsigned"           (set "ARG=-Unsigned")         else ^
if /I "%ARG%"=="--out-dir"            (set "ARG=-OutDir")
set "PS_ARGS=%PS_ARGS% %ARG%"
shift
goto parse_args

:append_list
set "CUR_VAR=%~1"
set "VAL=%~2"
call set "EXISTING=%%%CUR_VAR%%%"
if "%EXISTING%"=="" (
    set "%CUR_VAR%='%VAL%'"
) else (
    set "%CUR_VAR%=%EXISTING%,'%VAL%'"
)
exit /b 0

:run_ps
if not "%ADD_FILES%"=="" set "PS_ARGS=%PS_ARGS% -AddFile @(%ADD_FILES%)"
if not "%ADD_EFIS%"==""  set "PS_ARGS=%PS_ARGS% -AddEfi @(%ADD_EFIS%)"
if not "%DEL_FILES%"=="" set "PS_ARGS=%PS_ARGS% -DeleteFile @(%DEL_FILES%)"
powershell -NoProfile -ExecutionPolicy Bypass -Command "& '%SCRIPT_DIR%build-update.ps1' %PS_ARGS%"
exit /b %ERRORLEVEL%

:show_help
echo Usage: scripts\build-update.bat --version ^<ver^> [options]
echo.
echo Example:
echo   scripts\build-update.bat --version 1.0.0.2702 --from-build --github-release-tag os-v1.0.0.2702
exit /b 0
