# Artan OS — Build, ISO Generation & Virtual Machine Testing Guide

This guide explains how to compile the **Artan OS** UEFI bootloader (`artan-boot`), 64-bit bare-metal kernel (`artan-kernel`), standalone Ring 3 `.artapp` applications, the persistent SATA disk image (`build\artan-disk.img`), and the bootable **UEFI Live ISO** (`build\artan-os.iso`) for testing in **VirtualBox**, **QEMU**, or **VMware**.

---

## 1. Prerequisites

| Component | Requirement | Notes |
| --- | --- | --- |
| **OS / Shell** | Windows 10/11 — PowerShell 5.1+ | Runs `scripts\build.ps1` and `scripts\build-app.ps1` |
| **Rust Toolchain** | `stable` via `rustup` | Root `rust-toolchain.toml` automatically provisions `rust-src`, `llvm-tools`, `x86_64-unknown-uefi`, and `x86_64-unknown-none` |
| **Disk / ISO Packagers** | Zero external tools | `FatDiskBuilder.cs`, `IsoImageBuilder.cs`, and `ArtAppPacker.cs` run on built-in Windows .NET/C# (no `xorriso`, `oscdimg`, `mkisofs`, or Administrator privileges required) |
| **QEMU (Optional)** | `qemu-system-x86_64` + OVMF | Expects `edk2-x86_64-code.fd` or `OVMF.fd` in `C:\Program Files\qemu\share` |
| **VirtualBox (Optional)** | Oracle VirtualBox 6.1 / 7.x | Requires UEFI (`Enable EFI`) |

> **Zero External Crate Policy:** All workspace crates (`shared`, `boot`, `kernel`, `sdk/*`, `apps/*`) are strictly `#![no_std]` with zero `crates.io` dependencies and build completely offline.

---

## 2. Quick Start Commands

Run from the repository root (`c:\Onur\Artan OS Core`) in PowerShell:

```powershell
# 1. Standard Release LTO build (boot + kernel + 12 .artapp packages + build\artan-disk.img)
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

---

## 3. `scripts\build.ps1` Flag Reference

| Flag | Default | Description |
| --- | --- | --- |
| `-Release` | `false` (`debug`) | Builds all targets with Release LTO optimizations (recommended; significantly smaller kernel & `.artapp` binaries) |
| `-Iso` | `false` | Generates a bootable **UEFI Live ISO** (`build\artan-os.iso`) alongside `build\artan-disk.img`; when combined with `-Run` or `-BootOnly`, boots QEMU from `-cdrom build\artan-os.iso` |
| `-Run` | `false` | Launches QEMU immediately after building |
| `-BootOnly` | `false` | Skips compilation/staging and boots the existing image in QEMU |
| `-ResetDisk` | `false` | Builds a clean disk image without preserving prior user/data files from `build\artan-disk.img` |
| `-SoftwareTcg` | `false` | Uses multi-threaded QEMU software TCG (`-accel tcg,thread=multi`) instead of WHPX |
| `-Memory <size>` | `"4G"` | QEMU guest RAM allocation (e.g. `-Memory 2G`) |
| `-Cpus <count>` | `6` | QEMU virtual CPU core count |

---

## 4. Build Pipeline & Output Artifacts

`scripts\build.ps1` executes the following pipeline:

1. **UEFI Bootloader (`artan-boot`):** Built for `x86_64-unknown-uefi` and staged to `/EFI/BOOT/BOOTX64.EFI`.
2. **64-bit Kernel (`artan-kernel`):** Built for `x86_64-unknown-none` using `kernel\.cargo\config.toml` and `kernel\linker.ld` (higher-half `0xFFFFFFFF80000000+`) and staged to `/Boot/kernel.elf`.
3. **Standalone Ring 3 `.artapp` Applications:** Compiles 8 GUI apps (`calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `installer`) and 4 CLI/diagnostic tools (`note`, `crashtest`, `sysinfo`, `listdir`) against `sdk/libartan` and `sdk/libartan-ui`, then packs them into CRC32-verified `.artapp` containers via `ArtAppPacker.cs`. Also builds the sample installer package `/Artan/Users/calculator-setup.artapp`.
4. **System Asset Staging (`build\esp`):**
   - `assets\Images\*` -> `/System/ui/Images/`
   - `assets\Wallpapers\*` -> `/System/ui/Wallpapers/`
   - `assets\Icons\*` (232 Artan SVG vector icons) -> `/System/ui/Icons/`
   - `assets\Fonts\*.ttf` and optional `assets\Fonts\local\*.ttf` -> `/System/Fonts/`
   - `assets\Languages\*.artloc` -> `/System/Languages/`
5. **Persistent State Preservation:** Unless `-ResetDisk` is specified, existing `/Artan/Users`, `/Data/Apps`, `/Data/Logs`, `/Data/System`, and `/System/Logs` subtrees are extracted from `build\artan-disk.img` and carried into the new image.
6. **Disk & ISO Image Packaging:**
   - **`build\artan-disk.img` (64 MiB):** MBR (`0xEF` EFI System Partition at LBA `2048`) + VFAT LFN FAT16 disk image built by `FatDiskBuilder.cs`.
   - **`build\artan-os.iso` (~30 MiB when `-Iso` is passed):** Standards-compliant ECMA-119 ISO9660 + El Torito UEFI (`Platform 0xEF`, No-Emulation) optical image built by `IsoImageBuilder.cs`, embedding a 30 MiB raw FAT16 EFI partition containing `/Boot/live.flag`.

---

## 5. Building a Single `.artapp` Package (`scripts\build-app.ps1`)

To compile and pack an individual Ring 3 application (and optional Setup Installer) without rebuilding the kernel:

```powershell
# Build standard app package (build\apps\calculator.artapp)
.\scripts\build-app.ps1 apps\artan_calculator -Release

# Build app + Setup Installer package (build\apps\calculator-setup.artapp)
.\scripts\build-app.ps1 apps\artan_calculator -Release -Installer -OutDir build\apps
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
   - **Pointing Device:** **PS/2 Mouse** *(Recommended for full 8042 PS/2 pointer & scroll-wheel support)*
   - **Base Memory:** `2048 MB` or `4096 MB`
3. **System -> Processor:** `2` to `4` CPUs.
4. **Display:**
   - **Video Memory:** `64 MB` – `128 MB`
   - **Graphics Controller:** `VMSVGA` or `VBoxSVGA`
5. **Storage:**
   - Attach `build\artan-os.iso` to the **Optical Drive** (IDE or SATA).
   - Works cleanly both **without any virtual hard disk** and **with a brand-new unformatted `.vdi` hard disk** created by the VirtualBox wizard.

### 7.2. How Live ISO RAM-Disk Boot Works

- VirtualBox UEFI boots `\EFI\BOOT\BOOTX64.EFI` from the El Torito embedded FAT16 partition.
- `artan-boot` detects `\Boot\live.flag` (or read-only optical media), preloads the 30 MiB FAT16 image into `EFI_LOADER_DATA` RAM via `EFI_BLOCK_IO_PROTOCOL`, and passes its HHDM address and size to the kernel in `BootInfo` (v3).
- If no formatted Artan SATA hard disk is found (no HDD attached, or only a blank unformatted VDI is attached), the kernel automatically switches to the writable in-memory `ARTAN_LIVE` FAT16 RAM-Disk (`~20 MiB` free), enabling full read/write apps, logs, settings, fonts, icons, and wallpapers during the live session.

### 7.3. Optional: VirtualBox COM1 Serial Logging

To capture early bootloader and kernel logs in VirtualBox, enable **Serial Ports -> Port 1** (`COM1`, `0x3F8`, `IRQ4`) set to **Raw File**. Leaving COM1 disabled is also completely safe thanks to bounded UART transmit checks.

---

## 8. Troubleshooting

- **VirtualBox reports "No bootable medium found" (even with EFI enabled):**
  1. Ensure **General -> Basic -> Version** is set to **`Other/Unknown (64-bit)`** (not 32-bit `Other/Unknown`). When 32-bit is selected, VirtualBox loads 32-bit `VBoxEFI-x86.fd` and ignores 64-bit `\EFI\BOOT\BOOTX64.EFI`. Quick CLI fix (also enabling 64-bit Long Mode and hardware NX): `VBoxManage modifyvm "Artan OS Core" --ostype Other_64 --firmware efi64 --longmode on --pae on`
  2. Verify **System -> Motherboard -> Enable EFI** is checked.
- **Mouse cursor does not move in VirtualBox:** Change **System -> Motherboard -> Pointing Device** from `USB Tablet` to **PS/2 Mouse**.
- **QEMU WHPX unavailable on host:** Run with software acceleration: `.\scripts\build.ps1 -Run -SoftwareTcg`.
- **Adding custom TrueType fonts:** Drop `.ttf` files into `assets\Fonts\local\` (git-ignored) and rebuild with `.\scripts\build.ps1 -Release`.
