# Artan OS — System Requirements (`1.0.0.2701`)

**Language:** **English** · [Türkçe](docs/tr/REQUIREMENTS.md)  
**Related:** [README](README.md) · [Build & VM Guide](docs/en/build/BUILD-GUIDE.md) · [Roadmap](docs/en/ROADMAP.md) · [Documentation Index](docs/README.md)

This document lists the minimum and recommended hardware, firmware, virtualization, and host-build requirements for running and compiling **Artan OS** (`1.0.0.2701`).

---

## 1. Minimum vs. Recommended Requirements

| Component | Minimum (Supported Baseline) | Recommended |
| :--- | :--- | :--- |
| **Architecture & CPU** | 64-bit `x86_64` (`AMD64` / `Intel 64`), **1 logical core**, Long Mode, 4-level paging, `SYSCALL`/`SYSRET`, `SSE2` | **2–6 logical cores** (true SMP `INIT-SIPI-SIPI` supported up to `MAX_CPUS = 16`), hardware `NX/XD` (`EFER.NXE`), Local APIC / x2APIC, I/O APIC, HPET, `RDRAND` |
| **Firmware** | **64-bit UEFI (`x86_64`)** with **UEFI GOP** 32bpp linear framebuffer and ACPI `RSDP` (v1.0 or v2.0) | Modern UEFI (`OVMF` / EDK2 on VMs) with ACPI 2.0 `XSDT`/`MADT`/`HPET` tables |
| **Memory (RAM)** | **`256 MiB`** (persistent SATA disk, `1024×768` / `1280×720` minimal session)<br>**`512 MiB`** practical minimum (especially for UEFI Live ISO) | **`2 GiB – 4 GiB`** (`4G` default in build scripts for smooth `1600×900` / `1920×1080` frosted-glass compositing, media decoding, and screen recording) |
| **Display / GPU** | **`1024×768`**, 32bpp (`BGRX8888` / `RGBX8888`) via UEFI GOP | **`1280×720`, `1600×900`, or `1920×1080` @ 60 Hz** with Bochs VBE/BGA (`0x01CE`/`0x01CF`) or VMware SVGA II (`15AD:0405`) via `display_modeset.artdrv` |
| **Storage** | **`64 MiB`** persistent SATA disk image (`build/artan-disk.img`), **or** **`~31 MiB`** UEFI Live ISO (`build/artan-os.iso`, no hard disk required) | AHCI SATA controller (`64 MiB+` persistent disk), PCIe NVMe, or Legacy ATA/IDE |
| **Input Devices** | Legacy **8042 PS/2 keyboard (`IRQ1`)** and **PS/2 mouse (`IRQ12`)** (IntelliMouse 4-byte wheel supported) | **USB 3.x xHCI (`PCI 0C:03:30`)** with USB HID Keyboard, Mouse, or **Seamless Absolute USB Tablet** via `usb_xhci.artdrv` (PS/2 stays active as Ring 0 fallback) |
| **Audio** *(optional)* | None required to boot | Intel HD Audio (`ich9-intel-hda` + `hda-duplex`) or AC97 DMA via `audio_hda.artdrv` |
| **Network** *(optional)* | None required to boot | Intel e1000 (`8086:100E`), VirtIO-Net, or Realtek RTL8139/8169 via `.artdrv` |

> **Note on Legacy BIOS:** Legacy BIOS / CSM boot is **not supported**. Artan OS boots exclusively through its custom 64-bit UEFI bootloader (`artan-boot`, `/EFI/BOOT/BOOTX64.EFI`).

> **Note on RAM Footprint:**
> - **Kernel Heap:** Starts at **`1 MiB`** (`KERNEL_HEAP_START = 0xFFFFFFFFA0000000`) and grows dynamically on demand up to **`128 MiB`**.
> - **UEFI Live ISO Mode:** `artan-boot` preloads the entire El Torito FAT volume (`~30.34 MiB`, safety cap **`96 MiB`**) into RAM so the live session has a fast writable root filesystem without touching any hard disk.

---

## 2. Supported Hardware & `.artdrv` Driver Matrix

Artan OS keeps essential boot/recovery hardware resident in Ring 0 while delegating modular device drivers to isolated Ring 3 `.artdrv` containers:

| Subsystem | Ring 0 Core / Fallback | Ring 3 `.artdrv` Driver | Hardware / Notes |
| :--- | :--- | :--- | :--- |
| **Firmware & Boot** | `artan-boot` (UEFI) | — | GOP, ACPI `RSDP` v1.0/v2.0, El Torito Live ISO RAM-disk |
| **Timers & SMP** | PIT, PIC, RTC | — | Local APIC / x2APIC, I/O APIC, HPET, `INIT-SIPI-SIPI` (up to 16 cores) |
| **Storage** | AHCI SATA, NVMe, ATA/IDE | — | LBA48 SATA, PCIe NVMe, Legacy IDE, RamFS |
| **Keyboard & Mouse** | 8042 PS/2 (`IRQ1`/`IRQ12`) | `usb_xhci.artdrv` | USB 3.x xHCI + HID Keyboard, Mouse & Seamless Absolute Tablet |
| **Display Modeset** | UEFI GOP linear FB | `display_modeset.artdrv` | Dynamic `1024×768`, `1280×720`, `1600×900`, `1920×1080` (Bochs BGA / VMware SVGA II) |
| **GPU Adapter** | Class registry | `gpu.artdrv` *(+ 3rd-party `sample_vendor_gpu.artdrv`)* | PCI GPU enumeration & dirty-rect framebuffer bridge |
| **Audio** | Software mixer registry | `audio_hda.artdrv` | Intel HDA / AC97 DMA playback |
| **Ethernet Networking** | TCP/IP + TLS 1.3 stack | `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv` | Intel e1000, VirtIO-Net, Realtek RTL8139/8169 |
| **Power & Battery** | Class registry | `battery.artdrv` | ACPI EC battery / AC power state & Power Profiles |
| **Bluetooth** | Class registry | `bluetooth.artdrv` | Bluetooth HCI adapter / virtual HCI controller |
| **Telemetry** | Class registry | `sys_telemetry.artdrv` | Platform bridge telemetry with embedded firmware blob (`telemetry.fw`) |

---

## 3. Supported Filesystems & Formats

### Filesystems (Unified VFS)
| Filesystem | Access | Highlights |
| :--- | :--- | :--- |
| **AFS v1** *(Native)* | Read / Write | Journaled WAL, CRC32 superblocks/inodes, extents + inline files/symlinks, POSIX `mode`/`uid`/`gid`, `mkfs`, `fsck` |
| **FAT12 / FAT16 / FAT32** | Read / Write | VFAT Long File Names (LFN), FSInfo, primary system disk (`FAT16`) & Live ISO volume |
| **ext4** *(ext2/ext3 compat)* | Read / Write | Extent tree (`0xF30A`), legacy block pointers, symlinks, POSIX permissions |
| **NTFS 3.x** | Read-Only | `$MFT` + USA fixup, `$INDEX_ROOT` / `$INDEX_ALLOCATION`, resident/non-resident `$DATA`, UTF-16LE |
| **RamFS** | Read / Write | Ephemeral `/Data/Temp` scratchpad & Live ISO root overlay |

### Package, Media & Localization Formats
- **Native Containers:** `.artapp` (Ring 3 applications), `.artdrv` (Ring 3 drivers), `.artloc` (localization packs), `.artcut` (desktop shortcuts)
- **Images:** PNG (decode + fast LZ77 DEFLATE encode), JPEG, BMP, GIF, WebP, SVG (raster icon engine)
- **Video & Audio:** RIFF AVI (MJPEG recording/playback), WAV PCM, MP3 / Ogg / FLAC metadata & container parsing
- **Fonts:** TrueType (`.ttf`) with full Turkish UTF-8 coverage (`ç, ğ, ı, İ, ö, ş, ü`)

---

## 4. Supported Virtualization Environments

| Hypervisor | Recommended Configuration |
| :--- | :--- |
| **QEMU (`8+` / `11+`)** | `-machine q35` + OVMF (`edk2-x86_64-code.fd`), `-accel whpx,kernel-irqchip=off` (Windows) / `kvm` (Linux) / `hvf` (macOS) / `tcg,thread=multi` fallback, `-device qemu-xhci -device usb-kbd`, `-device ich9-intel-hda -device hda-duplex`, `-device e1000`. **Windows build scripts default to `-display sdl` + `-device usb-mouse`** (avoiding both GTK3 Win32 `DestroyCursor`/SVG warnings and QEMU 11.1.0's Windows SDL2 `usb-tablet` mode-switch deadlock; click captures the pointer and `Ctrl+Alt+G` releases it), while `--display gtk` / non-SDL backends use seamless `-device usb-tablet`. |
| **Oracle VirtualBox (`6.1` / `7.x`)** | **Enable EFI** checked (required), Pointing Device: **USB Tablet** (with USB 3.0 xHCI) or PS/2 Mouse, `2–4 GiB` RAM, `2–4` CPUs, attach `build/artan-os.iso` as optical drive. |
| **VMware (Workstation / Player)** | 64-bit guest with **UEFI** firmware enabled, `2–4 GiB` RAM, SATA/NVMe controller, attach `build/artan-os.iso`. |

See [Build & VM Guide](docs/en/build/BUILD-GUIDE.md) for step-by-step setup instructions.

---

## 5. Host Build Requirements

| Requirement | Details |
| :--- | :--- |
| **Host OS** | Windows 10/11 (`PowerShell`, `CMD`, or `Python 3.8+`), Linux, or macOS |
| **Rust Toolchain** | `stable` via `rustup` — root [`rust-toolchain.toml`](rust-toolchain.toml) automatically installs `rust-src`, `llvm-tools`, `x86_64-unknown-uefi`, and `x86_64-unknown-none` |
| **External Dependencies** | **None.** Zero `crates.io` dependencies, zero `pip` packages, zero external ISO/FAT tools (`xorriso`, `oscdimg`, `mkisofs` not required) |
| **Free Disk Space** | `~1–2 GiB` for Rust build artifacts (`target/`, `build/artan-disk.img`, `build/artan-os.iso`) |
| **Optional Emulator** | `qemu-system-x86_64` + OVMF firmware (`edk2-x86_64-code.fd` / `OVMF.fd`) for `--run` / `--boot-only` |
