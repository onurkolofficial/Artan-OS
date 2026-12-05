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

### Phase 5C — Artan OS Graphical Desktop & PS/2 Mouse (Completed)
- 8042 PS/2 auxiliary mouse driver (`IRQ12`) and double-buffered Vitre compositor (`Compositor`).
- `/System/ui/Themes/vitre.cfg`-themed Artan Vitre Window Manager featuring draggable **Artan Terminal**, interactive **File Explorer**, and live **System Monitor** windows.

### Phase 6 — Persistent Disk Writing & System Visual Assets (Completed)
- AHCI SATA `WRITE DMA EXT` (`0x35`) / `WRITE DMA` (`0xCA`) and `FLUSH CACHE` (`0xEA` / `0xE7`) hardware block writes.
- Writable `FAT16`/`FAT32` driver with mirrored FAT updates, VFAT `LFN` creation, copy-on-write `write_file`, `create_dir`, and `remove`.
- Persistent `64 MiB` MBR + FAT16 raw disk image (`build/artan-disk.img`), `SYS_MKDIR` / `SYS_REMOVE` / `SYS_SYNC` syscalls, Ring 3 `/Artan/Apps/note.elf`, and `assets/` -> `/System/ui/{Images,Wallpapers}` staging.
