# Artan OS — Architecture & Directory Layout

This document describes the repository layout, crate responsibilities, the kernel-wide canonical constants architecture, and the bootloader-to-kernel handoff contract for **Artan OS**.

## Directory Structure

```text
Artan OS Core/
├── Cargo.toml              # Workspace definition (shared, boot, kernel)
├── rust-toolchain.toml     # Pinned Rust channel and target triples
├── boot/                   # Custom UEFI bootloader (x86_64-unknown-uefi)
│   └── src/
│       ├── main.rs         # UEFI entry point, USB/installed/live probe & boot sequence
│       ├── boot_menu.rs    # UEFI Multi-OS Operating System Selector & LoadImage/StartImage chainloader
│       ├── uefi.rs         # Raw UEFI 2.x table, pointer, device-path & protocol bindings
│       ├── elf.rs          # ELF64 segment parser and loader
│       ├── paging.rs       # 4-level x86_64 page table builder
│       └── serial.rs       # Bootloader COM1 serial logger
├── kernel/                 # 64-bit Artan OS kernel (x86_64-unknown-none, zero runtime .unwrap())
│   ├── linker.ld           # Higher-half virtual layout (0xFFFFFFFF80000000)
│   └── src/
│       ├── main.rs         # Kernel entry point, fast boot & optional boot_selftest.cfg gate
│       ├── constants.rs    # Kernel-wide canonical constant namespaces (BOOL, PATH, DRIVER, SYSTEM)
│       ├── serial.rs       # COM1 UART driver, 64 KiB .bss timestamped dmesg ring & lock-free panic writer
│       ├── crash.rs        # Ring 3 crash isolation & Ring 0 Recovery Screen (16 GPRs, RBP backtrace, AP halt IPI)
│       ├── recovery.rs     # Standalone Ring 0 Recovery Environment (mouse + keyboard), fsck & one-shot Safe Mode
│       ├── security.rs     # Multi-user accounts, PBKDF2-HMAC-SHA256, per-task system write clearance & sessions
│       ├── i18n.rs         # Live .artloc localization engine (/System/Languages/*.artloc)
│       ├── font.rs         # TrueType (.ttf) + shared 8x16 UTF-8 typography engine
│       ├── ttf.rs          # From-scratch pure-integer TrueType glyph rasterizer
│       ├── framebuffer.rs  # GOP linear framebuffer graphics & text console
│       ├── shell/          # Modular diagnostic & administration shell (mod, fs_cmds, ui_cmds, net_cmds, hw_cmds, sys_cmds; dmesg/klog, selftest)
│       ├── arch/           # GDT, TSS, IDT (AP Halt IPI 0xFB, TLB Shootdown 0xFC), ACPI power & modular syscall/ (mod, user_mem, fs, proc, ui, media, sys)
│       ├── task/           # Multi-core SMP scheduler, FPU/SSE fxsave64, per-process CR3, ELF64/.artapp loader & artand
│       ├── memory/         # Memory subsystem (PMM, 4-level VMM + lock-free probe, Kernel Heap, dirty-rect SHM)
│       ├── fs/             # Unified Artan OS Overlay VFS (journaled AFS, FAT12/16/32, NTFS R/O, ext4, RamFS)
│       ├── ui/             # Artan UI Compositor, Window Server, Layer-Shell Bridge & Boot/Welcome Screens
│       │   ├── constants.rs    # UI constant namespaces (PANEL, LAUNCHER, THEME, APPS, CFG_KEY)
│       │   ├── compositor.rs   # Double-buffered compositor with scissor clipping
│       │   ├── effects.rs      # Per-surface blur/opacity, soft shadows & Power Saver override
│       │   ├── animation.rs    # 100 Hz Q16 fixed-point animation engine
│       │   ├── boot_splash.rs  # Pure-black Boot, minimal Welcome, Update & Shutdown/Restart screens
│       │   ├── live_welcome.rs # Mouse-enabled 2-card Live/Uninstalled Welcome Screen (Install / Try) & OS Selector preview
│       │   ├── lock_screen.rs  # Full-screen corner-widget Lock & Sign-In screen
│       │   ├── shell_svc.rs    # Ring 3 artan.desktop & artan.shell Layer-Shell host, --syssafemode & region SHM sync
│       │   ├── desktop.rs      # Desktop orchestrator, window server & IPC event loop (legacy Ring 0 popups retired)
│       │   └── apps/           # Ring 3 SHM window bridge (remote_window.rs)
│       ├── image/          # From-scratch 8-format pure-integer image codec suite (PNG, JPEG, GIF, WebP, BMP, ICO, TGA, PNM)
│       └── drivers/        # Platform drivers (APIC/IOAPIC/HPET, PIC, PIT, RTC, PS/2, PCI, AHCI, NVMe, .artdrv host, xHCI)
├── shared/                 # Common ABI (BootInfo v4, boot_flags), syscall IDs (58), shared 8x16 font (font8x16.rs), .artapp/.artdrv/.artloc parsers
├── sdk/                    # Standalone Ring 3 SDK crates (libartan, libartan-ui)
├── apps/                   # Isolated Ring 3 .artapp apps (calculator, settings, filemanager, terminal, monitor, devices, uikit, installer, cli)
├── tools/artapp-pack/      # CLI .artapp packager tool
├── assets/                 # Vector icons (Icons/), fonts (Fonts/), locales (Languages/*.artloc), images & wallpapers
├── scripts/                # Windows build, FAT16 disk builder, .artapp packager & QEMU scripts
└── docs/                   # Bilingual (tr/, en/) and App Developer (dev/) documentation
```

## Persistent Storage & Root VFS Hierarchy (`/`)

```text
/
├── Boot/                     # UEFI kernel.elf and boot.cfg
├── Artan/
│   ├── Apps/                 # User-installed .artapp packages
│   └── Users/                # Local user homes (/Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures})
├── Data/
│   ├── Apps/{app.id}/        # Persistent data for all system & user apps (settings.cfg, *.state, ...)
│   ├── Logs/{app.id}/log.txt # Per-application timestamped log files
│   ├── Logs/System/crash*    # System & Ring 3 crash dumps plus last_update.log
│   ├── System/               # OS system configurations (users.cfg, session.cfg, clock.cfg, ...)
│   └── Temp/                 # Ephemeral RAM-backed temporary workspace
└── System/                   # Read-only system apps, drivers, fonts, .artloc catalogs & UI assets
```

## Kernel-Wide Canonical Constants Architecture (`kernel/src/constants.rs`)

To eliminate scattered magic strings and ad-hoc localized aliases across the codebase, all configuration paths, serialized keys, option values, hardware/PCI class descriptors, and CLI aliases are centralized into zero-cost hierarchical compile-time `const` namespaces:

- **`kernel/src/constants.rs`:**
  - `BOOL`: Canonical boolean values (`TRUE`, `FALSE`, `ON`, `OFF`) plus shared `matches_any` / `parse_bool_flag` helpers.
  - `PATH`: All persistent VFS config paths (`PATH.CFG.*`), system directories (`PATH.DIR.*`), and built-in `.artapp` paths (`PATH.APP.*`).
  - `DRIVER`: Driver configuration keys, option values, and canonical English hardware descriptors (`DRIVER.POWER.*`, `DRIVER.KEYBOARD.*`, `DRIVER.CLOCK.*`, `DRIVER.AUDIO.*`, `DRIVER.DISPLAY.*`, `DRIVER.BLUETOOTH.*`, `DRIVER.NET.*`, `DRIVER.STORAGE.*`, `DRIVER.PCI.CLASS.*`).
  - `SYSTEM`: Core kernel subsystem constants (`SYSTEM.BOOT.*`, `SYSTEM.SECURITY.*`, `SYSTEM.LOCALE.*`, `SYSTEM.FONT.*`, `SYSTEM.AUTOSTART.*`, `SYSTEM.UPDATE.*`, `SYSTEM.IMAGE.*`).
- **`kernel/src/ui/constants.rs` (re-exported as `constants::ui`):**
  - `PANEL` (`SIZE`, `ALIGN`, `DOCK`, `LAYOUT`), `LAUNCHER` (`MODE`, `VIEW`, `SORT`, `ICON_SIZE`), `THEME` (`MODE`, `NAME`, `WALLPAPER`), `APPS` (`ID`, `ALIAS`, `CATEGORY`), and `CFG_KEY`.
- All kernel code, config files, hardware descriptors, and serial logs stay strictly English; user-facing translations live exclusively inside `/System/Languages/*.artloc` catalogs.

## Component Responsibilities

| Crate / Layer | Target | Responsibility |
| :--- | :--- | :--- |
| `artan-shared` | Shared (`#![no_std]`) | Defines `BootInfo`, syscall numbers, `.artapp` binary container, and `.artloc` catalog parsers. |
| `artan-boot` | `x86_64-unknown-uefi` | Runs under UEFI firmware; collects hardware info, loads `kernel.elf`, sets up paging, and jumps to the kernel. |
| `artan-kernel` | `x86_64-unknown-none` | The 64-bit OS kernel, platform drivers, and Artan UI window server linked at `0xFFFFFFFF80000000`. |
| `sdk/` + `apps/` | `x86_64-unknown-none` | Isolated Ring 3 (`0x400000`) standalone `.artapp` desktop and CLI applications. |

## Boot Handoff Contract (`BootInfo` v4), Multi-OS Selector & Live Welcome

Before calling `ExitBootServices`, `artan-boot` probes `\Boot\installed.flag`, `\Boot\live.flag`, `\Boot\boot.cfg`, and USB/removable device-path status (`EFI_DEVICE_PATH_PROTOCOL` / `EFI_BLOCK_IO_PROTOCOL`):

- **UEFI Operating System Selector (`boot/src/boot_menu.rs`) & Runtime OS Detector (`kernel/src/os_detector.rs`):** When Artan OS is installed (`\Boot\installed.flag` present, not Live ISO or USB media), `artan-boot` scans every UEFI EFI System Partition (`LocateHandleBuffer(ByProtocol, SimpleFileSystem)`) for curated Windows/Linux/BSD/macOS loaders and 2-level `\EFI\<Vendor>\[<SubDir>\]*.efi` binaries, validating every candidate against PE32+ (`MZ` + `PE\0\0` + `0x020B`) headers and merging any synced entries from `\Boot\os_entries.cfg`. If at least one external OS is detected (or `boot_menu=always` / `F10`), a modern double-buffered mouse (`SimplePointer` + `AbsolutePointer`) & keyboard selector renders with live TR/EN toggle, `[F5] Rescan`, countdown, `[F8] Safe Mode`, `[F9] Recovery`, and real UEFI `LoadImage` + `StartImage` chainloading. At runtime, **`os-detector`** (alias **`os -find`**) deep-scans mounted and unmounted FAT/NTFS/ext4/AFS partitions, validates PE32+ EFI images, manages manual entries, and syncs `\Boot\os_entries.cfg` / `\Boot\boot.cfg`.
- **2-Card Live / Uninstalled Welcome Screen (`kernel/src/ui/live_welcome.rs`):** When booted from Live ISO / USB media or when `/Data/System/installed.cfg` is absent, the kernel presents a mouse-enabled two-card choice screen (**"Install Artan OS"** / **"Try Artan OS"**) with live `TR | EN` switching (skipped automatically once installed; previewable via `bootscreen live`, while `bootscreen os-selector` / `os-detector preview` shows strictly real detected OS entries with live `[F5] Rescan`).
- **Fast Boot & In-Memory Diagnostics:** Synchronous boot self-tests (`crypto`, `afs`, `vault`, `script`) are deferred behind optional `/Data/System/boot_selftest.cfg` and runnable on demand via `selftest`. All kernel serial logs are mirrored into a 64 KiB `.bss` timestamped ring buffer inspected via `dmesg` / `klog`.

After calling `ExitBootServices`, `artan-boot` invokes `kernel_main(boot_info: *const BootInfo)` using the System V AMD64 calling convention (`extern "sysv64"`):

1. `BootInfo::magic` must equal `0x4E54_5241` (`"ARTN"`) and `BootInfo::version` must equal `4`.
2. `framebuffer` contains the GOP linear framebuffer base address, dimensions, stride, and pixel format.
3. `memory_map_addr` and `memory_map_len` reference the normalized `MemoryRegion` array built from the UEFI memory map.
4. `rsdp_addr` holds the physical address of the ACPI RSDP table when present.
5. `live_disk_addr` / `live_disk_len` carry the preloaded `ARTAN_LIVE` RAM-Disk when booting from optical Live ISO media.
6. `boot_flags` (`artan_shared::boot_flags`: `LIVE_ISO`, `USB_MEDIA`, `INSTALLED_MARKER`, `BOOT_MENU_SHOWN`, `FORCE_SAFE_MODE`, `FORCE_RECOVERY`) and `other_os_count` report the UEFI boot environment to the kernel.
