# Artan OS — Architecture & Directory Layout

This document describes the repository layout, crate responsibilities, and the bootloader-to-kernel handoff contract for **Artan OS**.

## Directory Structure

```text
Artan OS Core/
├── Cargo.toml              # Workspace definition (shared, boot, kernel)
├── rust-toolchain.toml     # Pinned Rust channel and target triples
├── .cargo/config.toml      # Kernel static linker flags (no external build.rs needed)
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
│       ├── main.rs         # Kernel entry point & interrupt-driven shell loop
│       ├── io.rs           # x86 port I/O primitives (inb, outb, io_wait)
│       ├── sync.rs         # Interrupt-safe spinlock (IrqSpinLock)
│       ├── serial.rs       # Kernel COM1 UART driver
│       ├── font.rs         # Built-in 8x8 ASCII bitmap font
│       ├── framebuffer.rs  # GOP linear framebuffer graphics & text console
│       ├── shell.rs        # Diagnostic shell (help, mem, heaptest, uptime, clear)
│       ├── arch/           # CPU descriptor tables, ISR & SYSCALL/SYSRETQ
│       │   ├── mod.rs
│       │   ├── gdt.rs
│       │   ├── idt.rs
│       │   └── syscall.rs
│       ├── task/           # Scheduler, per-process CR3 & Ring 3 ELF64 loader
│       │   ├── mod.rs
│       │   ├── elf_loader.rs
│       │   └── user.rs
│       ├── memory/         # Memory subsystem (PMM, 4-level VMM, Kernel Heap)
│       │   ├── mod.rs
│       │   ├── pmm.rs
│       │   ├── vmm.rs
│       │   └── heap.rs
│       ├── fs/             # Unified Artan OS Overlay VFS (FAT + RamFS)
│       │   ├── mod.rs
│       │   ├── fat.rs
│       │   └── ramfs.rs
│       ├── ui/             # Artan UI Desktop, Component Toolkit, Effects Engine & Image Codec
│       │   ├── mod.rs
│       │   ├── compositor.rs
│       │   ├── effects.rs
│       │   ├── animation.rs
│       │   ├── desktop.rs
│       │   ├── kit/        # Artan UI System Component Toolkit (Button, TextBox, Slider, ListView...)
│       │   ├── apps/       # Built-in Desktop Applications (Terminal, FileManager, Monitor, Settings, UiKit)
│       │   └── image/      # From-scratch PNG (Zlib/DEFLATE) & JPEG (SOF0/SOF2) decoders
│       │       ├── mod.rs
│       │       ├── png.rs
│       │       └── jpeg.rs
│       └── drivers/        # Platform drivers (PIC, PIT, RTC, PS/2 Kbd+Mouse, PCI, AHCI)
│           ├── mod.rs
│           ├── pic.rs
│           ├── timer.rs
│           ├── rtc.rs
│           ├── keyboard.rs
│           ├── mouse.rs
│           ├── pci.rs
│           └── ahci.rs
├── user/                   # Ring 3 user-space SDK (libartan) & ELF64 applications
│   ├── linker.ld           # Lower-half user virtual layout (0x0000000000400000)
│   └── src/
│       ├── lib.rs          # Syscall wrappers, print!/println!, _start
│       └── bin/
│           ├── hello.rs    # /Artan/Apps/hello.elf
│           ├── note.rs     # /Artan/Apps/note.elf (persistent notes utility)
│           ├── sysinfo.rs  # /System/Apps/sysinfo.elf
│           └── listdir.rs  # /System/Apps/listdir.elf
├── assets/                 # System branding images and wallpapers
│   ├── Images/             # -> /System/ui/Images (logo.png, artan-icon.png)
│   └── Wallpapers/         # -> /System/ui/Wallpapers (wallpaper_01..09.jpg, licenses)
├── shared/                 # Common ABI types shared between bootloader and kernel
│   └── src/lib.rs
├── scripts/                # Windows build, FAT16 disk builder, and QEMU scripts
│   ├── build.ps1
│   └── FatDiskBuilder.cs
└── docs/                   # Bilingual documentation (tr/ and en/)
```

## Component Responsibilities

| Crate | Target | Responsibility |
| :--- | :--- | :--- |
| `artan-shared` | Shared (`#![no_std]`) | Defines `#[repr(C)]` `BootInfo`, `FramebufferInfo`, and `MemoryRegion` handoff types. |
| `artan-boot` | `x86_64-unknown-uefi` | Runs under UEFI firmware; collects hardware info, loads `kernel.elf`, sets up paging, and jumps to the kernel. |
| `artan-kernel` | `x86_64-unknown-none` | The 64-bit OS kernel linked at `0xFFFFFFFF80000000`. |

## Boot Handoff Contract

After calling `ExitBootServices`, `artan-boot` invokes `kernel_main(boot_info: *const BootInfo)` using the System V AMD64 calling convention (`extern "sysv64"`):

1. `BootInfo::magic` must equal `0x4E54_5241` (`"ARTN"`).
2. `framebuffer` contains the GOP linear framebuffer base address, dimensions, stride, and pixel format.
3. `memory_map_addr` and `memory_map_len` reference the normalized `MemoryRegion` array built from the UEFI memory map.
4. `rsdp_addr` holds the physical address of the ACPI RSDP table when present.
