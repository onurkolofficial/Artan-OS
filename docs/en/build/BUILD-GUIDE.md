# Artan OS — Build, ISO Generation & Virtual Machine Testing Guide

This guide explains how to compile the **Artan OS** UEFI bootloader (`artan-boot`), 64-bit bare-metal kernel (`artan-kernel`), standalone Ring 3 `.artapp` applications, the persistent SATA disk image (`build\artan-disk.img`), and the bootable **UEFI Live ISO** (`build\artan-os.iso`) for testing in **VirtualBox**, **QEMU**, or **VMware**.

---

## 1. Prerequisites

| Component | Requirement | Notes |
| --- | --- | --- |
| **OS / Shell** | Windows (`PowerShell`, `CMD`), Linux/macOS (`sh`/`bash`), or `Python 3.8+` | `scripts/` provides `build.ps1`, `build.py`, `build.sh`, `build.bat` (and `build-app.*` for single `.artapp` builds) |
| **Rust Toolchain** | `stable` via `rustup` | Root `rust-toolchain.toml` automatically provisions `rust-src`, `llvm-tools`, `x86_64-unknown-uefi`, and `x86_64-unknown-none` |
| **Disk / ISO Packagers** | Zero external tools | `scripts/lib/*.py` (Python 3 stdlib, cross-platform) and `scripts/dotnet/*.cs` (built-in Windows .NET/C#) — no `xorriso`, `oscdimg`, `mkisofs`, `pip`, or Administrator privileges required |
| **QEMU (Optional)** | `qemu-system-x86_64` + OVMF | Auto-discovers OVMF on Windows, Linux, and macOS (override with `--ovmf <path>`) |
| **VirtualBox (Optional)** | Oracle VirtualBox 6.1 / 7.x | Requires UEFI (`Enable EFI`) |

> **Zero External Crate Policy:** All workspace crates (`shared`, `boot`, `kernel`, `sdk/*`, `apps/*`) are strictly `#![no_std]` with zero `crates.io` dependencies and build completely offline.

---

## 2. Quick Start Commands

Run from the repository root using your preferred shell or Python 3:

### PowerShell (Windows)

```powershell
# 1. Standard Release LTO build (33 targets: boot + kernel + 21 .artapp + 12 .artdrv + 256 MiB 3-Part Hybrid UEFI+AFS+Recovery build\artan-disk.img)
.\scripts\build.ps1 -Release

# 2. Build and launch immediately in QEMU (OVMF UEFI + WHPX)
.\scripts\build.ps1 -Release -Run

# 3. Build a bootable UEFI Live ISO for VirtualBox / QEMU / VMware (build\artan-os.iso)
.\scripts\build.ps1 -Release -Iso

# 4. Boot the generated ISO in QEMU as a pure optical CD-ROM (no hard disk)
.\scripts\build.ps1 -BootOnly -Iso

# 5. Clean rebuild resetting persistent user/log files on build\artan-disk.img
.\scripts\build.ps1 -Release -ResetDisk

# 6. Launch QEMU directly using the existing build\artan-disk.img without rebuilding
.\scripts\build.ps1 -BootOnly
```

### Python 3 (Windows / Linux / macOS)

```bash
python3 scripts/build.py --release --iso
python3 scripts/build.py --release --run
python3 scripts/build.py --boot-only --iso
```

### Windows CMD (`.bat`)

```bat
scripts\build.bat --release --iso
scripts\build.bat --release --run
scripts\build.bat -BootOnly -Display sdl
```

### POSIX `sh` / Bash (Linux / macOS / WSL / Git Bash)

```sh
./scripts/build.sh --release --iso
./scripts/build.sh --release --run
./scripts/build.sh --boot-only --iso
```

---

## 3. Build Flag Reference (`build.ps1` / `build.py` / `build.sh` / `build.bat`)

| PowerShell | Python / `sh` / `bat` | Default | Description |
| --- | --- | --- | --- |
| `-Release` | `--release` | `false` (`debug`) | Builds all targets with Release LTO optimizations (recommended; significantly smaller kernel & `.artapp` binaries) |
| `-Iso` | `--iso` | `false` | Generates a bootable **UEFI Live ISO** (`build/artan-os.iso`, embedding `\Boot\live.flag` with no installed markers so the 2-card Live Welcome screen appears) alongside `build/artan-disk.img`; when combined with `-Run`/`--run` or `-BootOnly`/`--boot-only`, boots QEMU from `-cdrom build/artan-os.iso` |
| — | `--uninstalled` | `false` | Omits `\Boot\installed.flag` and `/Data/System/installed.cfg` on `build/artan-disk.img` so you can test the 2-card **"Install / Try Artan OS"** screen on a SATA disk in QEMU |
| `-Run` | `--run` | `false` | Launches QEMU immediately after building |
| `-BootOnly` | `--boot-only` | `false` | Skips compilation/staging and boots the existing image in QEMU |
| `-ResetDisk` | `--reset-disk` | `false` | Builds a clean disk image without preserving prior user/data files from `build/artan-disk.img` |
| `-SoftwareTcg` | `--software-tcg` | `false` | Uses multi-threaded QEMU software TCG (`-accel tcg,thread=multi`) instead of WHPX/KVM/HVF |
| `-Memory <size>` | `--memory <size>` | `"4G"` | QEMU guest RAM allocation (e.g. `2G`) |
| `-Cpus <count>` | `--cpus <count>` | `6` | QEMU virtual CPU core count |
| `-Display <name>` | `--display <name>` | `sdl` on Windows (when available) | Optional QEMU display backend (`sdl`, `gtk`, `none`, etc.). On Windows, `sdl` automatically pairs with `-device usb-mouse` (avoiding both GTK3 Win32 `DestroyCursor`/SVG warnings and QEMU 11.1.0's Windows SDL2 `usb-tablet` deadlock; click captures and `Ctrl+Alt+G` releases). Non-SDL backends such as `gtk` use seamless `-device usb-tablet` |
| — | `--ovmf <path>` | *(auto)* | Optional explicit path to OVMF / `edk2-x86_64-code.fd` (Python / `sh`) |

---

## 4. Build Pipeline & Output Artifacts

`scripts\build.ps1` executes the following pipeline:

1. **UEFI Bootloader (`artan-boot`):** Built for `x86_64-unknown-uefi` and staged to `/EFI/BOOT/BOOTX64.EFI`.
2. **64-bit Kernel (`artan-kernel`):** Built for `x86_64-unknown-none` using `kernel\.cargo\config.toml` and `kernel\linker.ld` (higher-half `0xFFFFFFFF80000000+`) and staged to `/Boot/kernel.elf`.
3. **Standalone Ring 3 `.artapp` Applications (19 crates -> 21 packages):** Compiles **18 built-in GUI apps** (`desktop`, `shell`, `calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `installer`, `capture`, `notepad`, `photos`, `clock`, `video`, `media`, `archive`, `camera`) into `/System/Apps/*.artapp` and **3 CLI/diagnostic tools** (`crashtest`, `sysinfo`, `listdir` from `apps/artan_cli`) against `sdk/libartan` and `sdk/libartan-ui`, packed into CRC32 + Ed25519 signed `.artapp` containers via `scripts/lib/artapp_packer.py` (or `scripts/dotnet/ArtAppPacker.cs` on Windows PowerShell).
4. **Modular Ring 3 `.artdrv` Drivers (12 crates -> 12 packages):** Compiles **11 Official System Drivers** (`audio_hda`, `battery`, `bluetooth`, `camera_uvc`, `display_modeset`, `gpu`, `net_e1000`, `net_rtl81xx`, `net_virtio`, `sys_telemetry`, `usb_xhci`) into `/System/Drivers/*.artdrv` and **1 3rd-Party reference driver** (`sample_vendor_gpu.artdrv`) into `/Artan/Drivers/` via `scripts/lib/artdrv_packer.py` / `ArtDrvPacker.cs` (**33 build targets** total).
5. **System Asset Staging (`build\esp`):**
   - `assets\Images\*` -> `/System/ui/Images/`
   - `assets\Wallpapers\*` -> `/System/ui/Wallpapers/`
   - `assets\Icons\*` (Artan SVG vector icon pack) -> `/System/ui/Icons/`
   - `assets\Fonts\*.ttf` and optional `assets\Fonts\local\*.ttf` -> `/System/Fonts/`
   - `assets\Languages\*.artloc` -> `/System/Languages/`
6. **Clean Factory ISO & Persistent Local SATA Preservation:**
   - **`build/artan-os.iso` (when `--iso` / `-Iso` is passed):** Built from the clean factory `build/esp` tree **before** preserving local disk files, guaranteeing zero test logs, modified settings, or local user artifacts inside the ISO.
   - **`build/artan-disk.img` (256 MiB 3-Partition Hybrid UEFI + Native AFS + Hidden Recovery):** Unless `-ResetDisk` / `--reset-disk` is specified, existing `/Artan/Users`, `/Data/Apps`, `/Data/Logs`, `/Data/System`, and `/System/Logs` subtrees on `ARTAN_OS` as well as `/snapshots` restore points on `ARTAN_RECOVERY` are carried over into the local development disk image.
7. **Disk & ISO Image Packaging:**
   - **`build/artan-disk.img` (256 MiB):** **3-Partition Hybrid MBR** SATA image built by `scripts/lib/afs_disk.py`: Partition 1 (`0xEF`, `60 MiB` FAT16 `ARTAN_EFI` ESP), Partition 2 (`0x83`, `131 MiB` Native Journaled AFS `ARTAN_OS`), and Partition 3 (`0x27`, `64 MiB` Hidden Native AFS `ARTAN_RECOVERY` carrying the clean `/factory` image, `/snapshots`, and `/updates`), staging `\Boot\installed.flag` and `/Data/System/installed.cfg` (unless `--uninstalled` is passed).
   - **`build/artan-os.iso`:** Standards-compliant ECMA-119 ISO9660 + El Torito UEFI (`Platform 0xEF`, No-Emulation) optical image built by `scripts/lib/iso_builder.py` / `scripts/dotnet/IsoImageBuilder.cs`, embedding `/Boot/live.flag`.
   - **QEMU Audio & Hardware Configuration:** QEMU runners automatically attach `-device ich9-intel-hda -device hda-duplex` to expose full-duplex Intel HDA output (speakers/headphones) and Input Stream 0 microphone capture.

---

## 5. Building a Single `.artapp` Package (`build-app.*`)

To compile and pack an individual Ring 3 application (and optional Setup Installer) without rebuilding the kernel:

```powershell
# PowerShell
.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer -OutDir build\apps

# Python 3 (Windows / Linux / macOS)
python3 scripts/build-app.py apps/artan_calculator --release --installer --out-dir build/apps

# Windows CMD
scripts\build-app.bat apps\artan_calculator --release --installer --out-dir build\apps

# POSIX sh / Bash
./scripts/build-app.sh apps/artan_calculator --release --installer --out-dir build/apps
```

---

## 6. Fast Compile Checks (`cargo check`)

To verify code and warnings rapidly without generating disk/ISO images:

```powershell
# Check UEFI bootloader
cargo check -p artan-boot --target x86_64-unknown-uefi

# Check kernel (must run inside kernel/ so kernel/.cargo/config.toml linker flags apply)
Push-Location kernel
cargo check --target x86_64-unknown-none
Pop-Location
```

---

## 7. Testing in VirtualBox (`build\artan-os.iso`)

### 7.1. Recommended VirtualBox VM Configuration

1. **Create VM:**
   - **Name:** `Artan OS`
   - **Type:** `Other` | **Version:** `Other/Unknown (64-bit)`
2. **System -> Motherboard:**
   - **Enable EFI (special OSes only):** **Checked** *(Required — Artan OS uses a pure 64-bit UEFI bootloader)*
   - **Pointing Device:** **USB Tablet** *(recommended with USB 3.0 xHCI for seamless uncaptured pointer)* or **PS/2 Mouse**
   - **Base Memory:** `2048 MB` or `4096 MB`
3. **System -> Processor:** `2` to `4` CPUs *(Artan OS wakes all cores via true SMP `INIT-SIPI-SIPI` + Local APIC / I/O APIC / HPET)*.
4. **Display:**
   - **Video Memory:** `64 MB` – `128 MB`
   - **Graphics Controller:** `VMSVGA` or `VBoxSVGA` *(both support runtime multi-resolution switching via `display mode 1600x900` / `1920x1080`)*
5. **Audio & USB:**
   - **Audio Controller:** `Intel HD Audio` or `ICH AC97` *(both supported with hardware 48 kHz 16-bit Stereo DMA)*
   - **USB Controller:** `USB 3.0 (xHCI)` *(recommended for Seamless USB Tablet and USB Keyboard)*
6. **Storage:**
   - Attach `build\artan-os.iso` to the **Optical Drive** (IDE or SATA).
   - `AHCI SATA`, `PCIe NVMe`, and `PIIX4 IDE` hard disks are natively supported; works cleanly both **without any virtual hard disk** and **with a brand-new unformatted `.vdi` hard disk** via automatic `ARTAN_LIVE` RAM-Disk fallback.

### 7.2. How Live ISO RAM-Disk Boot Works

- VirtualBox UEFI boots `\EFI\BOOT\BOOTX64.EFI` from the El Torito embedded FAT16 partition.
- `artan-boot` detects `\Boot\live.flag` (or read-only optical media / USB device path), preloads the `ARTAN_LIVE` FAT16 image into `EFI_LOADER_DATA` RAM via `EFI_BLOCK_IO_PROTOCOL`, and passes its HHDM address, size, and `boot_flags` to the kernel in **`BootInfo` (v4)** — automatically presenting the mouse-enabled 2-card **"Install / Try Artan OS"** screen before entering the live desktop.
- If no formatted Artan SATA hard disk is found (no HDD attached, or only a blank unformatted VDI is attached), the kernel automatically switches to the writable in-memory `ARTAN_LIVE` FAT16 RAM-Disk (`~20 MiB` free), enabling full read/write apps, logs, settings, fonts, icons, and wallpapers during the live session.

### 7.3. Optional: VirtualBox COM1 Serial Logging

To capture early bootloader and kernel logs in VirtualBox, enable **Serial Ports -> Port 1** (`COM1`, `0x3F8`, `IRQ4`) set to **Raw File**. Leaving COM1 disabled is also completely safe thanks to bounded UART transmit checks.

---

## 8. Troubleshooting

- **VirtualBox reports "No bootable medium found" (even with EFI enabled):**
  1. Ensure **General -> Basic -> Version** is set to **`Other/Unknown (64-bit)`** (not 32-bit `Other/Unknown`). When 32-bit is selected, VirtualBox loads 32-bit `VBoxEFI-x86.fd` and ignores 64-bit `\EFI\BOOT\BOOTX64.EFI`. Quick CLI fix (also enabling 64-bit Long Mode and hardware NX): `VBoxManage modifyvm "Artan OS Core" --ostype Other_64 --firmware efi64 --longmode on --pae on`
  2. Verify **System -> Motherboard -> Enable EFI** is checked.
- **USB Tablet pointer does not move in VirtualBox:** Enable **USB 3.0 (xHCI)** under **USB** settings (or switch **Pointing Device** to **PS/2 Mouse** when using legacy OHCI 1.1).
- **QEMU WHPX unavailable on host:** Run with software acceleration: `.\scripts\build.ps1 -Run -SoftwareTcg`.
- **Adding custom TrueType fonts:** Drop `.ttf` files into `assets\Fonts\local\` (git-ignored) and rebuild with `.\scripts\build.ps1 -Release`.

---

## 9. Building Signed `.artupd` OTA Releases & GitHub Pages Hosting

- **Pack a signed release (`scripts/build-update.py` + `scripts/lib/artupd_packer.py`):**
  ```bash
  python scripts/build-update.py --version 1.0.0.2702 --channel stable --from-build \
    --summary "Artan OS Cumulative Update" --github-release-tag os-v1.0.0.2702 \
    --out-dir store/updates
  ```
  Generates `artan-os-<ver>.artupd` (CRC-32 + per-file SHA-256 + Ed25519), signed `manifest.cfg`, and `release.json` with zero external dependencies (add `--include-kernel` to also bundle `Boot/kernel.elf` and `EFI/BOOT/BOOTX64.EFI`).
- **Publish via GitHub Pages & GitHub Releases (`store/`, `scripts/build-github-repo.py`, `.github/workflows/deploy-pages.yml`):**
  ```bash
  python scripts/build-github-repo.py --validate-only
  python scripts/build-github-repo.py --out-dir dist/gh-pages
  ```
  Upload the `.artupd` / `.artapp` binaries to the matching GitHub Release tag and push `store/` updates to deploy the static Store & OTA API automatically via GitHub Pages. Point Artan OS via **System Settings → System Update** or `update config url https://<owner>.github.io/<repo>`.
