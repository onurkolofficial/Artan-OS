# Artan OS Build Scripts (`scripts/`)

Cross-platform build, `.artapp` application packaging, `.artdrv` modular driver packaging, 64 MiB MBR+FAT16 disk image creation, UEFI El Torito Live ISO generation, and QEMU launch scripts with **zero external dependencies** (no `xorriso`, `mkisofs`, `oscdimg`, `mtools`, or `pip` packages required).

## Directory Layout

```text
scripts/
├── build.py            # Cross-platform Python 3 master build/pack/ISO/QEMU runner
├── build-app.py        # Cross-platform Python 3 single .artapp / installer packager
├── build-drv.py        # Cross-platform Python 3 single .artdrv driver packager
├── new-app.py          # Cross-platform Python 3 Artan MVC app template generator (csd/tabs/sidebar/split/cli)
├── build.ps1           # Native Windows PowerShell runner (zero-Python via scripts/dotnet/)
├── build-app.ps1       # Native Windows PowerShell single .artapp packager
├── build-drv.ps1       # Native Windows PowerShell single .artdrv driver packager
├── new-app.ps1         # Windows PowerShell launcher for new-app.py
├── build.bat           # Windows CMD launcher (uses Python 3 if available, falls back to build.ps1)
├── build-app.bat       # Windows CMD single .artapp launcher
├── build-drv.bat       # Windows CMD single .artdrv launcher
├── new-app.bat         # Windows CMD MVC app generator launcher
├── build.sh            # POSIX shell launcher for Linux, macOS, WSL, and Git Bash
├── build-app.sh        # POSIX shell single .artapp launcher
├── build-drv.sh        # POSIX shell single .artdrv launcher
├── new-app.sh          # POSIX shell MVC app generator launcher
├── lib/                # Pure Python 3 stdlib binary builders
│   ├── artapp_packer.py
│   ├── artdrv_packer.py
│   ├── fat_disk.py
│   └── iso_builder.py
└── dotnet/             # Zero-dependency Windows .NET C# helpers used by *.ps1
    ├── ArtAppPacker.cs
    ├── ArtDrvPacker.cs
    ├── FatDiskBuilder.cs
    └── IsoImageBuilder.cs
```

## Quick Reference

| Environment | Full Release Build + ISO | Build & Run in QEMU | Scaffold New MVC App | Single `.artapp` + Installer | Single `.artdrv` Driver |
| --- | --- | --- | --- | --- | --- |
| **Python 3** (Win/Linux/macOS) | `python3 scripts/build.py --release --iso` | `python3 scripts/build.py --release --run` | `python3 scripts/new-app.py notes --layout csd` | `python3 scripts/build-app.py apps/artan_calculator --release --installer` | `python3 scripts/build-drv.py drivers/artan_drv_telemetry --release --system` |
| **PowerShell** (Windows) | `.\scripts\build.ps1 -Release -Iso` | `.\scripts\build.ps1 -Release -Run` | `.\scripts\new-app.ps1 notes -Layout csd` | `.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer` | `.\scripts\build-drv.ps1 drivers\artan_drv_telemetry -Release -System` |
| **CMD** (Windows) | `scripts\build.bat --release --iso` | `scripts\build.bat --release --run` | `scripts\new-app.bat notes --layout csd` | `scripts\build-app.bat apps\artan_calculator --release --installer` | `scripts\build-drv.bat drivers\artan_drv_telemetry --release --system` |
| **POSIX sh / Bash** (Linux/macOS/WSL) | `./scripts/build.sh --release --iso` | `./scripts/build.sh --release --run` | `./scripts/new-app.sh notes --layout csd` | `./scripts/build-app.sh apps/artan_calculator --release --installer` | `./scripts/build-drv.sh drivers/artan_drv_telemetry --release --system` |

> **Tip:** Both GNU (`--release --iso --display sdl`) and PowerShell (`-Release -Iso -Display sdl`) flag styles are accepted by `build.py`, `build-app.py`, `build-drv.py`, and the `.bat` wrappers. On Linux/macOS run `chmod +x scripts/*.sh scripts/*.py` once if needed.
