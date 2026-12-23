# Artan OS (`1.0.0.2701`)

**Language:** **English** · [Türkçe](README.tr.md)  
**Quick Links:** [System Requirements](REQUIREMENTS.md) · [Build & VM Guide](docs/en/build/BUILD-GUIDE.md) · [Roadmap](docs/en/ROADMAP.md) · [Documentation Index](docs/README.md) · [License](LICENSE)

![Architecture](https://img.shields.io/badge/Arch-x86__64%20UEFI-2563eb)
![Rust](https://img.shields.io/badge/Language-Rust%20%23!%5Bno__std%5D%20%2B%20ASM-ea580c)
![Dependencies](https://img.shields.io/badge/External%20Crates-0-16a34a)
![License](https://img.shields.io/badge/License-MIT-64748b)

**Artan OS** is a bare-metal **64-bit `x86_64` UEFI operating system** written from scratch in pure **`#![no_std]` Rust** and inline **`x86_64` assembly** — with **zero external crates**, **zero floating-point operations** in the kernel and UI framework, and a custom **hybrid Ring 3 frosted-glass desktop environment** built completely offline.

---

## Overview & Design Philosophy

Artan OS spans the entire stack from firmware handoff to daily desktop applications:

- **Zero External Dependencies:** No `crates.io` packages, no `pip` libraries, and no external ISO/FAT tools (`xorriso`, `oscdimg`, or `mkisofs`). Everything compiles offline from the repository root.
- **Crash-Isolated Hybrid Architecture:** Essential boot, memory, VFS, scheduling, and recovery primitives stay in Ring 0 (`kernel/`), while **applications (`.artapp`)**, **device drivers (`.artdrv`)**, and even the **desktop surface (`desktop.artapp`)** and **panel/dock/launcher (`shell.artapp`)** run in isolated Ring 3 processes protected by `[SVC]` safeguards and automatic Watchdog recovery.
- **Single-Source UI Framework (`artan-ui`):** Both Ring 0 system surfaces (Lock Screen, Modal Dialogs, Task Switcher, Dock Previews, Snap Flyout) and Ring 3 `.artapp` apps share the exact same `artan-ui` widget toolkit for consistent visuals, frosted-glass blur, and animation.
- **Clean Bilingual Localization:** Core source code, kernel logs, and documentation filenames remain strictly English; user-facing localization lives cleanly inside `.artloc` language packs (`en-US`, `tr-TR`).

---

## Key Features

### Kernel, SMP & Security
- **Custom UEFI Bootloader (`artan-boot`):** Pure Rust `x86_64-unknown-uefi` loader supporting GOP linear framebuffers, ACPI `RSDP` v1.0/v2.0 discovery, 4-level paging (`HHDM` + higher-half ELF64), and **El Torito UEFI Live ISO** RAM-disk preloading.
- **Multi-Core SMP & Hardware Timers:** ACPI `MADT` parsing, Local APIC / x2APIC, I/O APIC, HPET monotonic nanosecond timer, and true `INIT-SIPI-SIPI` SMP bring-up supporting up to **16 logical CPU cores** (`MAX_CPUS = 16`).
- **Memory & Isolation:** Physical bitmap frame allocator (4 KiB), dynamic kernel heap (`1 MiB → 128 MiB`), `W^X` page enforcement, hardware `NX/XD`, 4 KiB stack guard pages, ASLR, shared-memory IPC, and **53 defined syscalls** (`SYS_WRITE`..`SYS_EXIT`, including `SYS_DIALOG = 53` and `SYS_INPUT_POLL = 54`).
- **Recovery & Safety:** Multi-user authentication, **Run as Administrator (UAC)** password verification, Safe Mode (`F8`) and Recovery Environment (`F9`), animated Boot/Welcome/Power screens, and crash-log persistence (`/Data/Logs/System/`).

### Storage, Networking & Cryptography
- **Multi-Filesystem VFS:** Native journaled **AFS v1** (WAL replay, CRC32 superblocks/inodes, extents, POSIX permissions, `mkfs`/`fsck`), R/W **FAT12/16/32** (VFAT LFN), R/W **ext4**, R/O **NTFS 3.x**, ephemeral **RamFS**, and per-user `.Trash`.
- **Storage Controllers:** AHCI SATA (LBA48), PCIe NVMe, and Legacy ATA/IDE with automatic `/Volumes/<label>` discovery.
- **TCP/IP & Pure-Rust Crypto:** IPv4, ARP, ICMP, DHCP, DNS, stateful TCP, SNTP, SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS**, and **Ed25519** package/driver signing.

### Artan UI & Hybrid Desktop Shell
- **Frosted-Glass Desktop:** Independent blur & transparency controls for Panels, Windows, and Launcher; Light/Dark themes with live custom Accent Colors (`ColorPicker`); Power Saver mode automatically disables heavy effects.
- **Hybrid Ring 3 Shell (`desktop.artapp` + `shell.artapp`):** Configurable Top/Bottom/Dual panels, Floating/Content/Full-width dock with drag-to-reorder and multi-window grouping, 2-mode Launcher (Panel & Fullscreen, Grid/List, icon sizes), **44px Context Menus everywhere**, **Panel System Tray API**, and reactive **Quick Settings** capsule with inline submenus (`Wi-Fi`, `Bluetooth`, `Power`) & long-press direct toggle.
- **Unified `artan-ui` Toolkit (25+ Controls):** `Button`, `Tile`, `OptionRow`, `GridView`, `ListView`, `TableView`, `Slider`, `ColorPicker`, `ToggleSwitch`, `SegmentedControl`, `TabBar`, `Sidebar`, `ScrollView`, `ProgressBar`, `TextBox`, `TextInput`, `TextView`, `Label`, `Card`, `ImageView`, `ContextMenu`, `ModalDialog`, `SnapFlyout`, `Toast`.
- **Typography, Icons & Media:** 5-weight **Artan Sans** TrueType default font (full Turkish UTF-8), **231** Artan Vector Pack icons, premultiplied-alpha image scaling, native codecs for **PNG/JPEG/BMP/GIF/WebP**, **RIFF AVI MJPEG** recording/playback, async non-freezing compressed PNG screenshots, and **F11 Fullscreen** + **Game Input Foundation** (`SYS_INPUT_POLL` + Pointer Lock).

---

## Built-in Applications & Modular Drivers

### Ring 3 `.artapp` Applications (20 packages)
| Category | Applications |
| :--- | :--- |
| **Shell & System Services** | `desktop.artapp` (Layer 1 workspace), `shell.artapp` (Panel, Dock, Launcher & Popups), `installer.artapp` (Package Installer) |
| **System Management** | `settings.artapp` (Settings 2.0), `monitor.artapp` (System Monitor & `[SVC]` Manager), `devices.artapp` (Hardware Manager), `terminal.artapp` (Pipes `\|`, `>`, `>>`, Tab completion, history) |
| **Productivity** | `filemanager.artapp` (Search, GridView thumbnails, Trash), `notepad.artapp`, `calculator.artapp`, `clock.artapp`, `archive.artapp` |
| **Media & Capture** | `capture.artapp` (Screenshot & Screen Video Recorder), `photos.artapp`, `video.artapp`, `media.artapp` |
| **UI Showcase & CLI Tools** | `uikit.artapp`, `sysinfo.artapp`, `listdir.artapp`, `crashtest.artapp` (Crash Isolation test in `/Artan/Apps/`) |

### Ring 3 `.artdrv` Drivers (11 packages)
- **System Drivers (`/System/Drivers/`):** `display_modeset.artdrv`, `gpu.artdrv`, `audio_hda.artdrv`, `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv`, `usb_xhci.artdrv`, `battery.artdrv`, `bluetooth.artdrv`, `sys_telemetry.artdrv` *(+ embedded `telemetry.fw`)*
- **3rd-Party Reference (`/Artan/Drivers/`):** `sample_vendor_gpu.artdrv` (capability-sandboxed probe demonstrating unauthorized I/O denial)

---

## Quick Start (Build & Run)

Prerequisites: **Rust `stable`** (`rustup` reads [`rust-toolchain.toml`](rust-toolchain.toml) automatically) and optionally **QEMU + OVMF**. See [System Requirements](REQUIREMENTS.md) and [Build & VM Guide](docs/en/build/BUILD-GUIDE.md) for details.

```powershell
# PowerShell (Windows) — build Release + UEFI Live ISO
.\scripts\build.ps1 -Release -Iso

# Build and boot persistent SATA disk in QEMU (defaults to -display sdl on Windows)
.\scripts\build.ps1 -Release -Run

# Boot existing Live ISO in QEMU without rebuilding
.\scripts\build.ps1 -BootOnly -Iso
```

```bash
# Python 3 (Windows / Linux / macOS)
python3 scripts/build.py --release --iso
python3 scripts/build.py --release --run
python3 scripts/build.py --boot-only --iso
```

```bat
:: Windows CMD
scripts\build.bat --release --iso
scripts\build.bat --release --run
```

```sh
# POSIX sh / Bash (Linux / macOS / WSL / Git Bash)
./scripts/build.sh --release --iso
./scripts/build.sh --release --run
```

> **Tip:** In QEMU with `-device usb-tablet`, mouse movement is seamless (no grab required). Press **`Ctrl + Alt + G`** if you ever need to manually toggle relative pointer capture.

---

## Repository Structure

```text
Artan OS Core/
├── boot/         # Custom 64-bit UEFI bootloader (artan-boot)
├── kernel/       # Higher-half #![no_std] x86_64 kernel, VFS, SMP, TCP/TLS, compositor
├── shared/       # Zero-alloc ABI types, syscall IDs, .artapp & .artdrv formats
├── artan-ui/     # Single-source UI widget toolkit shared by Ring 0 and Ring 3
├── sdk/          # libartan, libartan-ui, and libartan-drv developer SDK crates
├── apps/         # 18 standalone Ring 3 application crates (20 .artapp packages)
├── drivers/      # 11 standalone Ring 3 .artdrv driver crates
├── assets/       # Artan Sans/OFL fonts, 231 vector icons, wallpapers, .artloc packs
├── scripts/      # Cross-platform builders (build.py, .ps1, .sh, .bat, build-app.*)
├── tools/        # Native artapp-pack CLI packer
├── docs/         # Bilingual documentation (en/ & tr/ with identical English filenames)
├── REQUIREMENTS.md
├── README.md
├── README.tr.md
└── LICENSE
```

---

## Documentation & Roadmap

Browse the full categorized index in [`docs/README.md`](docs/README.md):

- **Requirements & Build:** [System Requirements](REQUIREMENTS.md) · [Build & VM Guide](docs/en/build/BUILD-GUIDE.md) · [Roadmap](docs/en/ROADMAP.md)
- **Kernel & Drivers:** [Architecture](docs/en/kernel/ARCHITECTURE.md) · [SMP & Hardware](docs/en/kernel/SMP-HARDWARE-AND-DRIVERS.md) · [AFS & Multi-FS](docs/en/kernel/AFS-MULTIFS-AND-SECURITY.md) · [`.artdrv` Architecture](docs/en/kernel/DRIVER-ARCHITECTURE-ARTDRV.md)
- **Artan UI & Desktop:** [Hybrid Desktop Shell](docs/en/artan-ui/HYBRID-DESKTOP-SHELL.md) · [Artan UI Toolkit](docs/en/artan-ui/ARTAN-UI-TOOLKIT.md) · [Icons & Dialogs](docs/en/artan-ui/ICONS-DIALOGS-AND-SECURITY.md)
- **SDK & Packaging:** [App SDK Guide](docs/en/sdk/APP-SDK-GUIDE.md) · [Driver SDK Guide](docs/en/sdk/DRIVER-SDK-GUIDE.md) · [`.artapp` Format](docs/en/development/ARTAPP-FORMAT.md)

---

## License & Third-Party Assets

- **Source Code:** Licensed under the **MIT License** — see [`LICENSE`](LICENSE).
- **Branding Marks:** `assets/Images/logo.png` and `assets/Images/artan-icon.png` are proprietary marks of the Artan OS project (All Rights Reserved).
- **Fonts & Wallpapers:** Bundled `.ttf` fonts use **SIL Open Font License 1.1** (`assets/Fonts/OFL.txt`); wallpapers use the **Unsplash License**. See [`docs/LICENSES.md`](docs/LICENSES.md) for full attribution.
