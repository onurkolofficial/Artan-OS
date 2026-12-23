# Artan OS — Phase 6: Persistent Disk Writing (AHCI `WRITE DMA` + Writable FAT16/FAT32)

This document describes the **AHCI SATA DMA write/flush engine**, **writable FAT16/FAT32 filesystem driver**, **persistent `64 MiB` raw disk image (`artan-disk.img`)**, and **UI asset layout (`assets/`)** implemented from scratch in **Phase 6**.

## 1. Branding & Wallpaper Asset Organization (`assets/` -> `/System/ui/*`)

- To keep the repository root clean and clearly structured, visual assets live under `assets/`:
  - `assets/Images/`: `logo.png`, `artan-icon.png` -> staged into `/System/ui/Images/`.
  - `assets/Wallpapers/`: `wallpaper_01.jpg`..`wallpaper_09.jpg` and `wallpaper-licenses.txt` -> staged into `/System/ui/Wallpapers/`.

## 2. AHCI SATA `WRITE DMA` & `FLUSH CACHE` (`kernel/src/drivers/ahci.rs`)

- **Host-to-Device Write Direction (`W = 1 << 6`):** Sets bit 6 in `HbaCmdHeader::flags` after copying outgoing sector payloads into the 4 KiB physical DMA bounce frame.
- **LBA48 / LBA28 Commands:** Uses `ATA_CMD_WRITE_DMA_EXT` (`0x35`) or `ATA_CMD_WRITE_DMA_28` (`0xCA`) with strict LBA capacity bounds verification.
- **Non-Volatile Cache Flush:** Issues `ATA_CMD_FLUSH_CACHE_EXT` (`0xEA`) / `ATA_CMD_FLUSH_CACHE` (`0xE7`) so metadata and file updates immediately reach `artan-disk.img`.

## 3. Writable FAT16 / FAT32 Driver (`kernel/src/fs/fat.rs`)

- **Mirrored FAT Updates:** Cluster allocations and deallocations update every FAT copy (`FAT #0`, `FAT #1`) identically.
- **Copy-on-Write File Replacement:** Overwriting a file allocates and populates the new cluster chain *before* updating the directory entry and freeing old clusters, preventing data loss on full-disk errors.
- **Case-Preserving VFAT LFN:** Generates UTF-16LE Long File Name (`0x0F`) records plus collision-free `8.3` short aliases and checksums so mixed-case/long Artan OS names survive reboots intact.
- **Directory Growth & Deletion:** `create_dir` initializes standard `.` and `..` entries and dynamically extends cluster-chained directories; `remove` marks both LFN and 8.3 slots `0xE5` and reclaims clusters.

## 4. Persistent VFS Routing, Syscalls & `note.elf`

- **Persistent vs. Ephemeral Namespaces:**
  - `/Artan/*` (`/Artan/Users`, `/Artan/Apps`), `/Data/Artan`, `/Data/System`, `/System/Logs`, `/System/ui/Themes` -> persisted directly to the **AHCI SATA FAT** volume.
  - `/Data/Temp` -> kept in fast in-memory **`RamFS`**, resetting cleanly on reboot.
  - `/Boot`, `/System/Apps`, `/System/Drivers`, `/System/ui/{Images,Wallpapers,Cursors}` -> write-protected.
- **New System Calls:** Added `SYS_MKDIR (9)`, `SYS_REMOVE (10)`, and `SYS_SYNC (11)` across `shared`, `artan-kernel`, and `libartan`.
- **Ring 3 Persistent Notes App (`/Artan/Apps/note.elf`):** Reads, appends, and clears persistent timestamped user notes in `/Artan/Users/notes.txt`.

## 5. Persistent `64 MiB` Disk Image (`scripts/FatDiskBuilder.cs` & `scripts/build.ps1`)

- Generates a standard MBR (`0xEF` EFI System Partition at `LBA 2048`) + VFAT `FAT16` raw disk image (`build/artan-disk.img`, `64 MiB`) without requiring Windows Administrator privileges.
- Rebuilds (`.\scripts\build.ps1`) automatically preserve existing `/Artan/Users`, `/Data/Artan`, `/Data/System`, and `/System/Logs` subtrees unless `-ResetDisk` is specified, while `-BootOnly` boots QEMU directly off the existing disk image.
