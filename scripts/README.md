# Artan OS Build Scripts (`scripts/`)

Cross-platform build, `.artapp` packaging, 64 MiB MBR+FAT16 disk image creation, UEFI El Torito Live ISO generation, and QEMU launch scripts with **zero external dependencies** (no `xorriso`, `mkisofs`, `oscdimg`, `mtools`, or `pip` packages required).

## Directory Layout

```text
scripts/
├── build.py            # Cross-platform Python 3 master build/pack/ISO/QEMU runner
├── build-app.py        # Cross-platform Python 3 single .artapp / installer packager
├── build.ps1           # Native Windows PowerShell runner (zero-Python via scripts/dotnet/)
├── build-app.ps1       # Native Windows PowerShell single .artapp packager
├── build.bat           # Windows CMD launcher (uses Python 3 if available, falls back to build.ps1)
├── build-app.bat       # Windows CMD single .artapp launcher
├── build.sh            # POSIX shell launcher for Linux, macOS, WSL, and Git Bash
├── build-app.sh        # POSIX shell single .artapp launcher
├── lib/                # Pure Python 3 stdlib binary builders
│   ├── artapp_packer.py
│   ├── fat_disk.py
│   └── iso_builder.py
└── dotnet/             # Zero-dependency Windows .NET C# helpers used by *.ps1
    ├── ArtAppPacker.cs
    ├── FatDiskBuilder.cs
    └── IsoImageBuilder.cs
```

## Quick Reference

| Environment | Full Release Build + ISO | Build & Run in QEMU | Single `.artapp` + Installer |
| --- | --- | --- | --- |
| **Python 3** (Win/Linux/macOS) | `python3 scripts/build.py --release --iso` | `python3 scripts/build.py --release --run` | `python3 scripts/build-app.py apps/artan_calculator --release --installer` |
| **PowerShell** (Windows) | `.\scripts\build.ps1 -Release -Iso` | `.\scripts\build.ps1 -Release -Run` | `.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer` |
| **CMD** (Windows) | `scripts\build.bat --release --iso` | `scripts\build.bat --release --run` | `scripts\build-app.bat apps\artan_calculator --release --installer` |
| **POSIX sh / Bash** (Linux/macOS/WSL) | `./scripts/build.sh --release --iso` | `./scripts/build.sh --release --run` | `./scripts/build-app.sh apps/artan_calculator --release --installer` |

> **Tip:** Both GNU (`--release --iso --display sdl`) and PowerShell (`-Release -Iso -Display sdl`) flag styles are accepted by `build.py` and `build.bat`. On Linux/macOS run `chmod +x scripts/*.sh scripts/*.py` once if needed.
