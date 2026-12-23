# Artan OS — Phase 5B: Native Directory Hierarchy, `libartan` SDK & ELF64 Loader

This document describes the **native Artan OS root directory hierarchy**, per-process virtual address spaces (`CR3`), **Ring 3 ELF64 program loader**, and standalone Rust user-space applications (`user/`) built in **Phase 5B**.

## 1. Native Artan OS Root Hierarchy (`/`)

Rather than copying Linux/POSIX paths (`/bin`, `/etc`, `/usr`), Artan OS organizes `/` around its own clean hierarchy. The unified **Overlay VFS** (`kernel/src/fs/mod.rs`) merges the hardware **AHCI SATA FAT** partition with the writable **RamFS** layer directly under `/`:

```text
/
├── Boot/                   # Kernel ELF (kernel.elf) & boot config (write-protected)
├── Artan/
│   ├── Users/              # User home folders & documents
│   └── Apps/               # User-installed applications (e.g. hello.elf)
├── Data/
│   ├── Artan/              # Application data
│   ├── System/             # Persistent/runtime system state
│   └── Temp/               # Temporary files (e.g. last_sysinfo.txt)
└── System/
    ├── Apps/               # Core system utilities (sysinfo.elf, listdir.elf, write-protected)
    ├── Drivers/            # Driver descriptors & modules
    ├── Fonts/              # System fonts
    ├── Languages/          # Localization files (tr-TR.txt, en-US.txt)
    ├── Logs/               # Kernel & system logs (boot.log)
    └── ui/
        ├── Themes/         # UI themes (artan-ui.cfg)
        ├── Cursors/        # Cursor definitions (default.cur)
        └── Images/         # UI image assets
```

## 2. Per-Process `CR3` Isolation & ELF64 Loader (`kernel/src/task/elf_loader.rs`)

- **Private `PML4` (`CR3`):** Each Ring 3 process receives its own `4 KiB` `PML4` via `vmm::create_user_address_space`, sharing upper-half kernel mappings (`256..512`) while keeping lower-half user entries (`0..255`) completely isolated.
- **ELF64 Loading:** `PT_LOAD` segments are mapped starting at `0x0000_0000_0040_0000` with hardware `R/W/X` + `PAGE_USER` permissions alongside a `32 KiB` `NX` user stack (`0x0000_7FFF_FFFF_0000`) carrying command-line arguments `(rdi=arg_ptr, rsi=arg_len)`.
- **Zero-Leak Reclamation:** Every user code/data/stack frame and intermediate user `PT`/`PD`/`PDPT`/`PML4` frame is tracked in `Task::owned_frames` and returned to PMM by `reap_zombies` upon exit.

## 3. User-Space SDK (`user/` — `libartan`) & Built-In Apps

- `user/src/lib.rs` (`libartan`): `#![no_std]` syscall wrappers (`write_str`, `read_file`, `write_file`, `list_dir`, `getpid`, `uptime_ms`, `exit`), `print!` / `println!`, and `entry_point!`.
- `/Artan/Apps/hello.elf`: Reads CLI arguments and `/System/Languages/tr-TR.txt` to print a localized greeting from Ring 3.
- `/System/Apps/sysinfo.elf`: Queries `PID`, uptime, and `/System/ui/Themes/artan-ui.cfg`, then writes `/Data/Temp/last_sysinfo.txt`.
- `/System/Apps/listdir.elf`: Lists any Artan OS directory from Ring 3 via `SYS_LIST_DIR`.
