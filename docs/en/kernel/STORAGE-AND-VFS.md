# Artan OS — Storage Controllers, Multi-FS & Unified VFS (`1.0.0.2701`)

This document describes the unified block storage layer (`AHCI SATA`, `PCIe NVMe`, `Legacy ATA/IDE`, `Live ISO RAM-Disk`, `Loopback`), multi-filesystem drivers (`AFS`, `FAT12/16/32`, `NTFS 3.x`, `ext4`, `RamFS`), the **`/Volumes/*` mount policy**, and external/USB drive behavior in **Artan OS**.

---

## 1. Storage Controllers & Unified `BlockDevice` Layer

The block abstraction in `kernel/src/drivers/` and `kernel/src/fs/block.rs` decouples all filesystem drivers from any single hardware controller:

| Controller / Backend | Source File | Short Name | Capabilities |
| :--- | :--- | :--- | :--- |
| **AHCI 1.3 SATA DMA** | `kernel/src/drivers/ahci.rs` | `sata0` | PCI `01:06:01` discovery, 64-bit Bus Master DMA, 16-PRDT scatter-gather (`64 KiB` chunks), `LBA48`/`LBA28` read/write and `FLUSH CACHE` |
| **PCIe NVMe** | `kernel/src/drivers/nvme.rs` | `nvme0` | PCI `01:08:02` Admin/I/O queues, Namespace 1 (`NSID 1`) block read/write and flush |
| **Legacy ATA / PIIX4 IDE** | `kernel/src/drivers/ata_ide.rs` | `ide0` | Primary/secondary channel PIO `LBA28`/`LBA48` disk access |
| **Live ISO RAM-Disk** | `kernel/src/drivers/ahci.rs` | `ramdisk0` | Memory-backed root disk fallback during Live ISO boot |
| **Loopback / Memory Image** | `kernel/src/fs/block.rs` | `loop` | Runtime `.img` disk images mounted dynamically via `mount <image> <mountpoint>` |
| **USB Mass Storage (BOT/SCSI)** | `drivers/artan_drv_usb_xhci`, `kernel/src/drivers/usb_xhci.rs` | `usb0`–`usb7` | **Active (Phase 25B):** xHCI Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), hot-plug `/Volumes/<label>` auto-mount, and `eject` safe removal |

### Automatic Partition & Filesystem Probing (`block::scan_all_partitions`)

During boot, every detected physical drive is scanned in order for:

1. **GPT (`EFI PART`, LBA 1):** Up to 128 partition entries, decoding UTF-16LE GPT partition names as a label fallback.
2. **MBR (`0x1BE..0x1FE`, LBA 0):** All active primary partitions.
3. **Raw Superfloppy:** Unpartitioned filesystems starting directly at LBA 0.

The first `2 KiB` of each partition is inspected by `probe_fs_and_label()` to automatically classify `AFS`, `ext4`, `NTFS 3.x`, or `FAT12/16/32`.

---

## 2. Unified VFS Hierarchy (`kernel/src/fs/mod.rs`)

Artan OS uses a single POSIX-style root tree instead of drive letters (`C:`, `D:`):

| Mountpoint | Backend | Access | Purpose |
| :--- | :--- | :--- | :--- |
| `/` | Native Journaled **`AFS`** (`ARTAN_OS`, 131 MiB) *(FAT fallback on Live ISO)* | **R/W** | System (`/System`), users (`/Artan/Users`), app data (`/Data/Apps`), and logs (`/Data/Logs`) |
| *(Ring 0 Internal)* | Hidden Native Journaled **`AFS`** (`ARTAN_RECOVERY`, 64 MiB, MBR `0x27`) | **Kernel-Only (`RECOVERY_AFS`)** | Clean factory system image (`/factory`), restore points (`/snapshots`), offline boot op queue (`pending_op.cfg`), and future `/updates` — completely invisible in `/Volumes`, File Manager, and Ring 3 apps |
| `/Data/Temp` | **`RamFS`** (`ramfs.rs`) | **R/W (Ephemeral)** | In-memory temporary scratchpad cleared on every reboot |
| `/Volumes/<label>` | `AFS`, `FAT12/16/32`, `NTFS 3.x`, `ext4` | **R/W** or **R/O** per FS | All non-root, non-recovery partitions, secondary hard drives, loopback images, and USB volumes |

### `/Volumes/<label>` Naming Priority

`auto_mount_secondary_partitions()` assigns each secondary partition a unique mount name in the following order:

1. **Filesystem volume label** (`AFS` superblock label, `FAT` BPB label, `ext4` superblock label, `NTFS` `$VOLUME_NAME`).
2. **GPT UTF-16LE partition name** (when the filesystem label is empty).
3. **Controller + partition fallback:** `<controller>p<index>` (e.g., `sata0p2`, `nvme0p1`, `ide0p1`).
4. **Collision deduplication:** Appends `_<part_index>` when an identical label is already mounted (e.g., `DATA_2`).

---

## 3. External Hard Drives, Secondary Disks & USB Drives

**Yes — in Artan OS, all secondary internal drives, external hard disks, and USB storage devices mount under `/Volumes/<label>`**, automatically surfacing in:
- **File Manager's** left sidebar under **`DRIVES`**, and
- **System Settings → Storage** drive selector (via `mount raw` telemetry).

### Current Implementation (`1.0.0.2701`) vs Phase 25B Roadmap

| Scenario | `1.0.0.2701` Status | Mount Path |
| :--- | :--- | :--- |
| **Secondary drive on another bus attached at boot** *(e.g., SATA root + NVMe or ATA/IDE drive)* | **Active** — auto-discovered and mounted on boot | `/Volumes/<label>` (or `nvme0p1` / `ide0p1`) |
| **Extra partitions on the primary disk** *(AFS, FAT32, NTFS, ext4)* | **Active** — auto-mounted on boot | `/Volumes/<label>` |
| **Runtime disk images (`.img`)** | **Active** — `mount <image> /Volumes/<name>` & `unmount` | `/Volumes/<name>` |
| **Plug-and-play USB Flash / External USB HDD (BOT/SCSI)** | **Active (Phase 25B)** — `usb_xhci.artdrv` probes xHCI Bulk + SCSI, auto-mounts via `DiskKind::Usb(0..7)`, and refreshes File Manager live | `/Volumes/<label>` *(or `/Volumes/USB*` fallback)* + `eject` safe removal (`SYNCHRONIZE CACHE(10)`) |
| **Multi-port SATA (`sata1`, `sata2`) & runtime disk hot-plug rescan** | **Phase 25B (Planned)** — currently probes the first active drive per controller type | `/Volumes/<label>` |

---

## 4. Hidden Boot, Firmware & Recovery Partitions (`ARTAN_EFI` & `ARTAN_RECOVERY`)

On the **256 MiB 3-partition Hybrid UEFI + AFS + Recovery** system disk (`scripts/lib/afs_disk.py`):
- **Partition 1 (`ARTAN_EFI`, 60 MiB FAT16, `0xEF`):** Mounted at `/Volumes/ARTAN_EFI` for bootloader/firmware maintenance (`os-detector sync`, `mount`), while **File Manager** hides firmware/boot volumes (`ARTAN_EFI`, `EFI`, `ESP`, `EFI_SYSTEM`) from `DRIVES` and `/Volumes` by default unless **Show Hidden Files** is enabled.
- **Partition 2 (`ARTAN_OS`, 131 MiB AFS, `0x83`):** Primary active root filesystem (`/`).
- **Partition 3 (`ARTAN_RECOVERY`, 64 MiB AFS, `0x27`):** Mounted strictly inside Ring 0 (`RECOVERY_AFS` in `kernel/src/fs/mod.rs`) and **never exposed under `/Volumes`, `list_mounts()`, File Manager, or Ring 3 syscalls**. Accessed exclusively by `kernel/src/backup.rs`, the Ring 0 Recovery Environment, and admin-verified `backup` commands (including Settings → System Backup & Restore).
- The File Manager sidebar is organized into three scrollable categories: **`PLACES`** (user folders & Trash), **`DRIVES`** (`System Drive` `/` + user-facing `/Volumes/*` volumes), and **`SYSTEM`** (`System Apps` `/System/Apps`).

---

## 5. Supported Filesystems Summary

See [`AFS-MULTIFS-AND-SECURITY.md`](AFS-MULTIFS-AND-SECURITY.md) for the on-disk AFS layout, WAL journal replay, and security enforcement details.

| Filesystem | Module | Access | Highlights |
| :--- | :--- | :--- | :--- |
| **`AFS`** | `kernel/src/fs/afs.rs` | **R/W (WAL)** | 4 KiB blocks, CRC32 superblocks/inodes, `AFSJRNL1` crash recovery, extents + 128 B inline data, POSIX `mode`/`uid`/`gid`, symlinks |
| **`FAT12 / 16 / 32`** | `fat.rs`, `fat_vol.rs` | **R/W** (FAT16/32) | VFAT UTF-16LE LFN, dual FAT mirror sync, FAT32 `FSInfo`, UEFI ESP support |
| **`NTFS 3.x`** | `kernel/src/fs/ntfs.rs` | **R/O** | `$MFT` + USA fixup, `$INDEX_ROOT`/`$INDEX_ALLOCATION`, resident/non-resident `$DATA`, UTF-16LE |
| **`ext4` (ext2/3)** | `kernel/src/fs/ext4.rs` | **R/W** *(without metadata_csum)* | 1/2/4 KiB blocks, Extent Tree (`0xF30A`) + indirect blocks, symlinks, POSIX permissions |
| **`RamFS`** | `kernel/src/fs/ramfs.rs` | **R/W** | In-memory `/Data/Temp` scratchpad |

---

## 6. Shell Commands & VFS Syscalls

- **Shell (`kernel/src/shell.rs`):**
  - `mount [list | raw | <image_path> <mountpoint>]` — lists active mounts (`mount raw` emits machine-readable `MOUNT|path|label|fs|rw/ro|total|free|source` records for System Settings) or mounts a loopback disk image.
  - `unmount <mountpoint>` — flushes dirty buffers and cleanly detaches a mounted volume.
  - `eject <mountpoint | label | usb0>` — syncs VFS buffers, sends SCSI `SYNCHRONIZE CACHE(10)`, and safely detaches a USB drive.
  - `vault [status | init <passphrase> | unlock <passphrase> | lock | selftest]` — manages the transparent `ChaCha20-Poly1305` encrypted AFS Home Vault at `/Artan/Users/<user>/Vault/*`.
  - `mkfs afs <image_path> [kib] [label]`, `fsck [repair | afs <vol|img>]`, `sync`, `disk`
  - `ls [path]`, `cat <path>`, `write <path> <text>`, `mkdir <path>`, `rm <path>`, `stat <path>`, `chmod`, `chown`, `ln -s`
- **Syscalls (`kernel/src/arch/syscall.rs`):**
  - `SYS_READ_FILE (6)`, `SYS_WRITE_FILE (7)`, `SYS_MKDIR (9)`, `SYS_REMOVE (10)`, `SYS_SYNC (11)`
  - `SYS_FS_OP (55)` — `STAT`, atomic `RENAME`, chunked `READ_RANGE` / `WRITE_CHUNK` for large files, and **Hybrid Asynchronous File Operations** (`JOB_SUBMIT`, `JOB_STATUS`, `JOB_CTL`)

---

## 7. Hybrid Asynchronous File Operations & Vault/Recovery Consistency

- **Kernel Background Worker (`kernel/src/fs/fileops.rs`):** Copy, move, trash, and permanent delete requests submitted via `SYS_FS_OP::JOB_SUBMIT` run in a dedicated preemptible kernel worker in `64 KiB` streaming chunks (`CHUNK_BYTES`), supporting multiple concurrent jobs, `Pause` / `Resume` / `Cancel` / `Dismiss` via `JOB_CTL` (gated by `STORAGE_WRITE` or trusted shell/filemanager apps), start/finish desktop toast notifications, and live progress telemetry (`FOP|...`) for the panel indicator ring and floating job cards.
- **Explicit VFS Error Propagation:** Directory creation (`CreateDir`), file removal (`RemoveFile`), and directory cleanup (`RemoveEmptyDir`) propagate underlying VFS errors cleanly to the active job state instead of failing silently.
- **Encrypted Vault Boundary Safety (`kernel/src/fs/mod.rs`, `vault.rs`):** `read_file_range`, `write_file_chunk`, and `rename` transparently detect active `/Artan/Users/<user>/Vault/*` paths so chunked transfers and cross-Vault or intra-Vault renames always decrypt/re-seal with path-bound AEAD AAD rather than leaking or corrupting `ARTANVLT` ciphertext.
- **AFS-Aware Recovery `fsck` (`kernel/src/recovery/mod.rs`):** Recovery Mode `run_fsck` detects native AFS root mounts (`fs::is_root_afs()`) and audits both `ARTAN_OS` (`fs::fsck_afs("/")`) and the hidden `ARTAN_RECOVERY` partition (`fs::recovery_fsck()`) — superblocks, backup superblocks, WAL journals, inodes, and block bitmaps — falling back to FAT audit only on FAT-backed disks.
