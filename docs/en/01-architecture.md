# Artan OS — Architecture & Directory Layout

This document describes the repository layout, crate responsibilities, the kernel-wide canonical constants architecture, and the bootloader-to-kernel handoff contract for **Artan OS**.

## Directory Structure

```text
Artan OS Core/
├── Cargo.toml              # Workspace definition (shared, boot, kernel)
├── rust-toolchain.toml     # Pinned Rust channel and target triples
├── boot/                   # Custom UEFI bootloader (x86_64-unknown-uefi)
│   └── src/
│       ├── main.rs         # UEFI entry point and boot sequence
│       ├── uefi.rs         # Raw UEFI 2.x table and protocol bindings
│       ├── elf.rs          # ELF64 segment parser and loader
│       ├── paging.rs       # 4-level x86_64 page table builder
│       └── serial.rs       # Bootloader COM1 serial logger
├── kernel/                 # 64-bit Artan OS kernel (x86_64-unknown-none)
│   ├── linker.ld           # Higher-half virtual layout (0xFFFFFFFF80000000)
│   └── src/
│       ├── main.rs         # Kernel entry point & boot pipeline
│       ├── constants.rs    # Kernel-wide canonical constant namespaces (BOOL, PATH, DRIVER, SYSTEM)
│       ├── crash.rs        # Crash isolation, Ring 0 Recovery/Panic screen & crash logs
│       ├── recovery.rs     # Standalone Ring 0 Recovery Environment, fsck & Safe Boot Mode
│       ├── security.rs     # Multi-user accounts, privilege elevation & session lifecycle
│       ├── i18n.rs         # Live .artloc localization engine (/System/Languages/*.artloc)
│       ├── font.rs         # TrueType (.ttf) + 8x16 UTF-8 typography engine
│       ├── ttf.rs          # From-scratch pure-integer TrueType glyph rasterizer
│       ├── framebuffer.rs  # GOP linear framebuffer graphics & text console
│       ├── shell.rs        # System diagnostic and administration shell
│       ├── arch/           # GDT, TSS, IDT, SYSCALL/SYSRETQ & ACPI power control (power.rs)
│       ├── task/           # Scheduler, per-process CR3, ELF64/.artapp loader & autostart
│       ├── memory/         # Memory subsystem (PMM, 4-level VMM, 96 MiB Kernel Heap, SHM)
│       ├── fs/             # Unified Artan OS Overlay VFS (writable FAT16/32 + RamFS)
│       ├── ui/             # Artan UI Desktop, Window Server, Effects Engine & Image Codecs
│       │   ├── constants.rs    # UI constant namespaces (PANEL, LAUNCHER, THEME, APPS, CFG_KEY)
│       │   ├── compositor.rs   # Double-buffered compositor with scissor clipping
│       │   ├── effects.rs      # Per-surface blur/opacity, soft shadows & Power Saver override
│       │   ├── animation.rs    # 100 Hz Q16 fixed-point animation engine
│       │   ├── boot_splash.rs  # Pure-black Boot, minimal Welcome, Update & Shutdown/Restart screens
│       │   ├── lock_screen.rs  # Full-screen corner-widget Lock & Sign-In screen
│       │   ├── start_menu.rs   # 2-mode (Panel / Full-Screen) Launcher (Grid/List, A-Z/Flat, S/M/L)
│       │   ├── panel.rs        # 3-mode floating/docked panels & drag-to-reorder Dockbar
│       │   ├── desktop.rs      # Desktop orchestrator, window server & IPC event loop
│       │   ├── kit/            # Artan UI widget toolkit (Layout, Card, Button, TextBox, Slider...)
│       │   ├── apps/           # Ring 3 SHM window bridge (remote_window.rs)
│       │   └── image/          # From-scratch 8-format pure-integer image codec suite
│       │       ├── mod.rs      # Unified ImageBuffer, AnimatedImage & Catmull-Rom resampler
│       │       ├── png.rs      # PNG (RFC 1950 Zlib / RFC 1951 DEFLATE)
│       │       ├── jpeg.rs     # Baseline (SOF0) & Progressive (SOF2) JPEG
│       │       ├── gif.rs      # GIF87a/89a LZW + multi-frame animation compositing
│       │       ├── bmp.rs      # BMP / DIB (1..32-bpp, RLE8/RLE4, Bitfields)
│       │       ├── ico.rs      # Windows ICO / CUR (embedded PNG or DIB + AND mask)
│       │       ├── tga.rs      # Truevision TGA (uncompressed & RLE)
│       │       ├── pnm.rs      # Netpbm P1–P6 (PBM / PGM / PPM)
│       │       └── webp/       # WebP (VP8L RFC 9649 + VP8 RFC 6386 + VP8X/ALPH/ANMF)
│       └── drivers/        # Platform drivers (PIC, PIT, RTC, PS/2, PCI, AHCI, NVMe, e1000, HDA, BT, ACPI, GPU, CPU, xHCI)
├── shared/                 # Common ABI, syscall IDs, .artapp container & .artloc parser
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

## Boot Handoff Contract

After calling `ExitBootServices`, `artan-boot` invokes `kernel_main(boot_info: *const BootInfo)` using the System V AMD64 calling convention (`extern "sysv64"`):

1. `BootInfo::magic` must equal `0x4E54_5241` (`"ARTN"`).
2. `framebuffer` contains the GOP linear framebuffer base address, dimensions, stride, and pixel format.
3. `memory_map_addr` and `memory_map_len` reference the normalized `MemoryRegion` array built from the UEFI memory map.
4. `rsdp_addr` holds the physical address of the ACPI RSDP table when present.
