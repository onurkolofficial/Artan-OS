# Artan OS — Phase 5A: Storage, AHCI SATA, FAT & VFS

This document describes the PCI bus scanner, **AHCI 1.3 SATA DMA** block driver, **FAT12/16/32** filesystem reader, writable **RamFS**, and unified **Virtual File System (VFS)** implemented from scratch in **Phase 5A**.

## 1. PCI Scanner & AHCI SATA DMA Driver (`kernel/src/drivers/`)

- **PCI Enumeration (`pci.rs`):** Scans PCI buses via Mechanism #1 (`0xCF8` / `0xCFC`) to locate AHCI 1.0 controllers (`01:06:01`), enables **PCI Bus Mastering** and **Memory Space** decoding, and extracts `BAR5` (`ABAR`).
- **AHCI Port Engine (`ahci.rs`):**
  1. Maps `ABAR` MMIO via `vmm::ensure_mmio_mapped` and enables `GHC.AE`.
  2. Locates an attached `SATA_SIG_ATA` (`0x00000101`) drive, stops its command/FIS engines, and rebases `CLB`, `FB`, and `CTBA` onto PMM-allocated `4 KiB` physical frames.
  3. Issues `ATA_CMD_IDENTIFY` (`0xEC`) via DMA to extract drive model, sector count, and LBA48 capability.
  4. Performs DMA sector reads (`READ DMA EXT` `0x25` / `READ DMA` `0xC8`).

## 2. Filesystems & Unified VFS (`kernel/src/fs/`)

| Mountpoint | Backend | Capabilities |
| :--- | :--- | :--- |
| `/` | Virtual Root | Lists active VFS mountpoints (`/disk` and `/ram`). |
| `/disk` | `fat.rs` (AHCI SATA) | Auto-detects MBR, GPT, and superfloppy VBRs; reads **FAT12 / FAT16 / FAT32** with both `8.3` short names and **VFAT Long File Names (`LFN`)**. |
| `/ram` | `ramfs.rs` (In-Memory) | Full hierarchical read/write/mkdir/delete (`write`, `mkdir`, `rm`). |

## 3. Shell Commands & File Syscalls

- **Interactive Shell (`shell.rs`):** Added `ls [path]`, `cat <path>`, `write /ram/<file> <text>`, `mkdir /ram/<dir>`, `rm /ram/<path>`, and `disk`.
- **Syscalls (`arch/syscall.rs`):** Added `SYS_READ_FILE = 6` and `SYS_WRITE_FILE = 7` with `PAGE_USER` buffer validation in preparation for Phase 5B Ring 3 ELF binaries.
