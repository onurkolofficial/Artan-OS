# Artan OS — Development Roadmap

This document outlines the phased, sequential plan for building **Artan OS** completely from scratch. Each phase ends with a verifiable, working milestone.

## Core Principles

- **From-Scratch Bootloader & Kernel:** Not a Linux distribution; built around our own custom UEFI bootloader (`artan-boot`) and 64-bit kernel (`artan-kernel`).
- **Zero External OS/UEFI Crates:** UEFI protocol bindings, ELF loading, memory managers, and hardware drivers are implemented directly inside the repository.
- **Language & Architecture:** `#![no_std]` Rust + inline `x86_64` Assembly.
- **Host Environment:** Native Windows development using `rustup` + `QEMU` (OVMF UEFI).

---

## Phases

### Phase 0 — Skeleton & Toolchain Setup (Completed)
- Install Rust (`x86_64-unknown-uefi`, `x86_64-unknown-none`) and QEMU on Windows.
- Establish a simple, clearly separated directory layout (`boot/`, `kernel/`, `shared/`, `scripts/`, `docs/`).
- Draft the shared `BootInfo` ABI contract.
- Verify that both `artan-boot` and `artan-kernel` compile cleanly.

### Phase 1 — Bootloader to Kernel Handoff (Completed)
- Implement raw UEFI `SystemTable`, `BootServices`, `GOP`, and `SimpleFileSystem` bindings in `artan-boot`.
- Read `kernel.elf` from the EFI System Partition (ESP) and load its segments via an ELF64 loader.
- Set up higher-half page tables (`PML4`), call `ExitBootServices`, and jump to `kernel_main(&BootInfo)`.
- Initialize COM1 serial logging and render early text/status screen on the framebuffer inside `artan-kernel`.

### Phase 2 — CPU Tables, Interrupts, and Input (Completed)
- Configure the GDT (Global Descriptor Table) and 64-bit TSS (with `IST1` Double Fault stack).
- Set up the 256-entry IDT, assembly ISR stubs, and CPU exception handlers (including `#BP` self-test).
- Initialize dual 8259A PIC (`32..47`), `100 Hz` 8254 PIT timer, and 8042 PS/2 keyboard driver with interactive console.

### Phase 3 — Memory Management (Completed)
- Build the Physical Memory Manager (PMM) backed by the normalized UEFI memory map.
- Build the Virtual Memory Manager (VMM) managing 4-level `x86_64` paging and unmapping boot identity entries.
- Implement a coalescing kernel heap allocator enabling Rust's `alloc` crate, plus live `mem` / `heaptest` shell commands.

### Phase 4 — Multitasking & User Space (Completed)
- Implement kernel threads, preemptive context switching, and a Round-Robin scheduler.
- Transition into `Ring 3` user mode with a hardware `syscall`/`sysretq` interface and Ring 3 fault isolation.

### Phase 5A — Storage, AHCI SATA, FAT & VFS (Completed)
- PCI bus scanner and AHCI 1.3 SATA DMA block device driver (`IDENTIFY` + `READ DMA`).
- Unified VFS mounting FAT12/16/32 (`/disk`) and writable in-memory RamFS (`/ram`).
- Interactive `ls`, `cat`, `write`, `mkdir`, `rm`, `disk` shell commands and `SYS_READ_FILE` / `SYS_WRITE_FILE` syscalls.

### Phase 5B — Native Directory Hierarchy, `user/` SDK & ELF64 Loader (Completed)
- Unified Overlay VFS rooted at Artan OS's native hierarchy (`/Boot`, `/Artan/*`, `/Data/*`, `/System/*`).
- Per-process isolated `CR3` virtual address spaces and Ring 3 ELF64 loader (`elf_loader.rs`).
- Standalone `user/` crate (`libartan` + compiled Ring 3 apps `hello.elf`, `sysinfo.elf`, `listdir.elf`).

### Phase 5C — Artan UI Graphical Desktop & PS/2 Mouse (Completed)
- 8042 PS/2 auxiliary mouse driver (`IRQ12`) and double-buffered Artan UI compositor (`Compositor`).
- `/System/ui/Themes/artan-ui.cfg`-themed Artan UI Window Manager featuring draggable **Artan Terminal**, interactive **File Manager (`filemanager`)**, and live **System Monitor** windows.

### Phase 6 — Persistent Disk Writing & System Visual Assets (Completed)
- AHCI SATA `WRITE DMA EXT` (`0x35`) / `WRITE DMA` (`0xCA`) and `FLUSH CACHE` (`0xEA` / `0xE7`) hardware block writes.
- Writable `FAT16`/`FAT32` driver with mirrored FAT updates, VFAT `LFN` creation, copy-on-write `write_file`, `create_dir`, and `remove`.
- Persistent `64 MiB` MBR + FAT16 raw disk image (`build/artan-disk.img`), `SYS_MKDIR` / `SYS_REMOVE` / `SYS_SYNC` syscalls, Ring 3 `/Artan/Apps/note.elf`, and `assets/` -> `/System/ui/{Images,Wallpapers}` staging.

### Phase 7A — Image Decoder (PNG/JPEG) & Artan UI Effects Engine (Completed)
- Zero-dependency `#![no_std]` **PNG** (Zlib/DEFLATE + 5 scanline filters + RGBA8888 alpha) and **JPEG** (Baseline `SOF0` + Progressive `SOF2` DCT, `4:2:0`/`4:4:4`) decoders with area-averaged smooth scaling (`scale_smooth`).
- **Artan UI Effects Engine (`effects.rs`):** O(1) sliding-window separable frosted-glass backdrop blur, alpha blending, multi-layer soft ambient drop shadows, rounded corners, and specular glass border profiles.
- Live `artan-icon.png` top-bar badge, live PNG/JPEG thumbnail preview inside **File Manager**, and `imginfo` / `fx` shell commands.

### Phase 7B — Real-Time Clock (CMOS / RTC) & Desktop Architecture (Completed)
- `x86_64` CMOS/RTC hardware clock driver (BCD/Binary decoding, century & timezone offset support).
- Live date/time display on active panels and real FAT creation/modification timestamps on persistent disk writes.
- **Modular Artan UI Desktop Architecture:** 3-mode persistent `PanelManager` (`TopOnly`, `BottomOnly`, `TopAndBottom`), dynamic `WindowManager` with 3 controls (`—`, `□`, `×`) + 8-way edge/corner resizing, and formal `onCreate -> onStart -> onResume <-> onPause -> onSaveState -> onClose` `DesktopApp` lifecycle.

### Phase 7C — Artan Start Menu, Wallpaper Manager & Light/Dark Themes (Completed)
- Panel-aware frosted-glass **Artan Start Menu** (`logo.png` header, app launchers, quick theme toggle, and hardware **Reboot / ACPI Shutdown** power controls).
- Live system-wide **Light Theme (`Artan UI Light`)** and **Dark Theme (`Artan UI Dark`)** switching.
- Interactive **Wallpaper & Appearance** app previewing and applying `/System/ui/Wallpapers/wallpaper_01..09.jpg` and persisting theme, panel, and wallpaper choices across cold reboots in `/Data/System/desktop.cfg` & `/System/ui/Themes/artan-ui.cfg`.

### Phase 7D — System Animation Engine & Bicubic Wallpaper Pipeline (Completed)
- `100 Hz` timer-synchronized `Q16` fixed-point tweening engine with 6 easing curves (`Linear`, `SmoothStep`, `CubicOut`, `CubicIn`, `QuartOut`, `SpringOut`) and live `anim` shell control.
- Smooth window open spring bloom, close dissolve, fly-to-pill minimize/unminimize, maximize/panel reflow glides, focus gradient cross-fades, and Start Menu slide/fade animations.
- Ortho-normalized JPEG `IDCT`, JFIF `4:2:0` bilinear chroma interpolation, and single-pass 2-stage separable **Catmull-Rom Bicubic** (`load_from_vfs_cover`) wallpaper resampling.

### Phase 7E — Artan UI Component Toolkit (Completed)
- Reusable native **Artan UI** widget library (`kernel/src/ui/kit/`), client pointer capture/hover, and extended keyboard navigation: `Button`, `TextBox`, `CheckBox`, `ToggleSwitch`, `SelectBox`, `Slider`, `ProgressBar`, `TabBar`, and `ListView`.
- Refactored 3-tab **Wallpaper & Appearance** (`SettingsApp`) with live effects/animation sliders plus the interactive **Artan UI Component Studio** (`open uikit`) app.
