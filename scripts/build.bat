@echo off
setlocal EnableExtensions

set "SCRIPT_DIR=%~dp0"

REM Prefer native Python 3 runner when available (handles both --release and -Release flags).
py -3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    py -3 "%SCRIPT_DIR%build.py" %*
    exit /b %ERRORLEVEL%
)

python -c "import sys; sys.exit(0 if sys.version_info >= (3, 8) else 1)" >nul 2>&1
if not errorlevel 1 (
    python "%SCRIPT_DIR%build.py" %*
    exit /b %ERRORLEVEL%
)

REM Zero-Python fallback: translate common GNU flags and invoke PowerShell build.ps1.
set "PS_ARGS="
:parse_args
if "%~1"=="" goto run_ps
set "ARG=%~1"
if /I "%ARG%"=="--release"      (set "ARG=-Release")      else ^
if /I "%ARG%"=="--run"          (set "ARG=-Run")          else ^
if /I "%ARG%"=="--reset-disk"   (set "ARG=-ResetDisk")    else ^
if /I "%ARG%"=="--boot-only"    (set "ARG=-BootOnly")     else ^
if /I "%ARG%"=="--iso"          (set "ARG=-Iso")          else ^
if /I "%ARG%"=="--uninstalled"  (set "ARG=-Uninstalled")  else ^
if /I "%ARG%"=="--software-tcg" (set "ARG=-SoftwareTcg")  else ^
if /I "%ARG%"=="--memory"       (set "ARG=-Memory")       else ^
if /I "%ARG%"=="--cpus"         (set "ARG=-Cpus")         else ^
if /I "%ARG%"=="--display"      (set "ARG=-Display")      else ^
if /I "%ARG%"=="--help"         goto show_help
set "PS_ARGS=%PS_ARGS% %ARG%"
shift
goto parse_args

:run_ps
powershell -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT_DIR%build.ps1" %PS_ARGS%
exit /b %ERRORLEVEL%

:show_help
echo Usage: scripts\build.bat [options]
echo.
echo Options:
echo   --release      / -Release      Release LTO build
echo   --iso          / -Iso          Build bootable UEFI Live ISO (build\artan-os.iso)
echo   --uninstalled  / -Uninstalled  Build disk without installed markers (Live Welcome)
echo   --run          / -Run          Launch QEMU after building
echo   --boot-only    / -BootOnly     Boot existing image in QEMU without rebuilding
echo   --reset-disk   / -ResetDisk    Rebuild disk without preserving user/log files
echo   --software-tcg / -SoftwareTcg  Use multi-threaded QEMU software TCG
echo   --memory SIZE  / -Memory SIZE  QEMU guest RAM (default: 4G)
echo   --cpus COUNT   / -Cpus COUNT   QEMU virtual CPUs (default: 6)
echo   --display NAME / -Display NAME QEMU display backend (e.g. sdl, gtk, none)
exit /b 0
