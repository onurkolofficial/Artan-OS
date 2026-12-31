# Artan OS Build Scripts (`scripts/`)

Cross-platform build, `.artapp` application packaging, `.artdrv` modular driver packaging, `.artupd` OTA update signing, static GitHub Pages Store/OTA repository generation, 256 MiB Hybrid UEFI+AFS+Recovery disk image creation, UEFI El Torito Live ISO generation, MVC app scaffolding, and QEMU launch scripts with **zero external dependencies** (no `xorriso`, `mkisofs`, `oscdimg`, `mtools`, or `pip` packages required).

Every build & packaging command works natively in **both** **Python 3** (`scripts/lib/`) and **zero-Python Windows PowerShell / .NET** (`scripts/dotnet/`).

## Directory Layout

```text
scripts/
├── build.py                # Cross-platform Python 3 master build/pack/AFS/ISO/QEMU runner
├── build-app.py            # Cross-platform Python 3 single .artapp / installer packager
├── build-drv.py            # Cross-platform Python 3 single .artdrv driver packager
├── build-update.py         # Cross-platform Python 3 signed .artupd OTA bundle packager
├── build-github-repo.py    # Cross-platform Python 3 static GitHub Pages Store & OTA builder
├── new-app.py              # Cross-platform Python 3 Artan MVC app template generator CLI
├── build.ps1               # Native Windows PowerShell runner (zero-Python via scripts/dotnet/)
├── build-app.ps1           # Native Windows PowerShell single .artapp packager (.NET)
├── build-drv.ps1           # Native Windows PowerShell single .artdrv driver packager (.NET)
├── build-update.ps1        # Native Windows PowerShell signed .artupd OTA packager (.NET)
├── build-github-repo.ps1   # Native Windows PowerShell GitHub Store & OTA builder (.NET)
├── new-app.ps1             # Native Windows PowerShell Artan MVC app generator (.NET)
├── build.bat               # Windows CMD launcher (Python 3 if available, else build.ps1)
├── build-app.bat           # Windows CMD single .artapp launcher
├── build-drv.bat           # Windows CMD single .artdrv launcher
├── build-update.bat        # Windows CMD signed .artupd OTA launcher
├── build-github-repo.bat   # Windows CMD GitHub Store & OTA builder launcher
├── new-app.bat             # Windows CMD MVC app generator launcher
├── build.sh                # POSIX shell launcher for Linux, macOS, WSL, and Git Bash
├── build-app.sh            # POSIX shell single .artapp launcher
├── build-drv.sh            # POSIX shell single .artdrv launcher
├── build-update.sh         # POSIX shell signed .artupd OTA launcher
├── build-github-repo.sh    # POSIX shell GitHub Store & OTA builder launcher
├── new-app.sh              # POSIX shell MVC app generator launcher
├── lib/                    # Pure Python 3 stdlib libraries & asset helpers
│   ├── __init__.py
│   ├── afs_disk.py         # 256 MiB Hybrid UEFI ESP + Native AFS + Hidden Recovery builder
│   ├── artapp_packer.py    # CRC32 + Ed25519 .artapp & installer packager
│   ├── artdrv_packer.py    # CRC32 + Ed25519 .artdrv driver packager
│   ├── artupd_packer.py    # CRC32 + SHA-256 + Ed25519 .artupd OTA & manifest.cfg builder
│   ├── fat_disk.py         # Raw FAT16 ESP & legacy 64 MiB MBR+FAT16 builder/preserver
│   ├── generate_app_icons.py # Pillow-based squircle app icon generator (optional dev tool)
│   ├── github_repo.py      # Static GitHub Pages Store & OTA validator/generator
│   ├── iso_builder.py      # ECMA-119 ISO9660 + El Torito UEFI (0xEF) Live ISO builder
│   └── new_app.py          # Standalone Artan MVC app template generator library
└── dotnet/                 # Zero-dependency Windows .NET C# 5 helpers used by *.ps1
    ├── AfsDiskBuilder.cs
    ├── ArtAppPacker.cs
    ├── ArtDrvPacker.cs
    ├── ArtUpdPacker.cs
    ├── FatDiskBuilder.cs
    ├── GitHubRepoBuilder.cs
    ├── IsoImageBuilder.cs
    └── NewAppGenerator.cs
```

## Quick Reference

| Environment | Full Release Build + ISO | Build & Run in QEMU | Scaffold New MVC App | Single `.artapp` + Installer | Single `.artdrv` Driver | Signed `.artupd` OTA | GitHub Pages Store Repo |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Python 3** (Win/Linux/macOS) | `python3 scripts/build.py --release --iso` | `python3 scripts/build.py --release --run` | `python3 scripts/new-app.py notes --layout csd` | `python3 scripts/build-app.py apps/artan_calculator --release --installer` | `python3 scripts/build-drv.py drivers/artan_drv_telemetry --release --system` | `python3 scripts/build-update.py --version 1.0.0.2702 --from-build` | `python3 scripts/build-github-repo.py --validate-only` |
| **PowerShell (.NET)** (Windows) | `.\scripts\build.ps1 -Release -Iso` | `.\scripts\build.ps1 -Release -Run` | `.\scripts\new-app.ps1 notes -Layout csd` | `.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer` | `.\scripts\build-drv.ps1 drivers\artan_drv_telemetry -Release -System` | `.\scripts\build-update.ps1 -Version 1.0.0.2702 -FromBuild` | `.\scripts\build-github-repo.ps1 -ValidateOnly` |
| **CMD** (Windows) | `scripts\build.bat --release --iso` | `scripts\build.bat --release --run` | `scripts\new-app.bat notes --layout csd` | `scripts\build-app.bat apps\artan_calculator --release --installer` | `scripts\build-drv.bat drivers\artan_drv_telemetry --release --system` | `scripts\build-update.bat --version 1.0.0.2702 --from-build` | `scripts\build-github-repo.bat --validate-only` |
| **POSIX sh / Bash** (Linux/macOS/WSL) | `./scripts/build.sh --release --iso` | `./scripts/build.sh --release --run` | `./scripts/new-app.sh notes --layout csd` | `./scripts/build-app.sh apps/artan_calculator --release --installer` | `./scripts/build-drv.sh drivers/artan_drv_telemetry --release --system` | `./scripts/build-update.sh --version 1.0.0.2702 --from-build` | `./scripts/build-github-repo.sh --validate-only` |

> **Tip:** Both GNU (`--release --iso --display sdl`) and PowerShell (`-Release -Iso -Display sdl`) flag styles are accepted by all Python scripts and `.bat` wrappers. On Linux/macOS run `chmod +x scripts/*.sh scripts/*.py` once if needed.
