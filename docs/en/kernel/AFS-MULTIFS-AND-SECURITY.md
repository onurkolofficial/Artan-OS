# Phase 20 — Multi-Filesystem (`AFS`, `FAT32`, `NTFS`, `ext4`), Security Hardening & Release `1.0.0.2701`

This document summarizes **Artan OS 1.0.0.2701**'s native journaled **`AFS` (Artan File System)**, unified **`FAT32` / `NTFS` / `ext4`** drivers, **Phase 20B** capability sandboxing & memory hardening, and unified **`1.0.0.2701`** release standardization.

---

## 1. Unified Block & Partition Layer (`kernel/src/fs/block.rs`)

- **Controller-Agnostic `BlockDevice`:** Uniform sector and byte I/O across AHCI SATA, PCIe NVMe, Legacy ATA/IDE, Live ISO RAM-Disk, and VFS-backed loopback `.img` files.
- **Automatic Partition & Signature Discovery (`scan_all_partitions`):** Scans **128-entry GPT (`EFI PART`)**, **MBR**, and raw superfloppy volumes on every physical controller and auto-mounts secondary partitions under **`/Volumes/<label>`**.

| Filesystem | Signature / Offset | Access | Highlights |
| --- | --- | --- | --- |
| **`AFS`** (`afs.rs`) | `"ARTANFS1"` @ `0x00` | **R/W (WAL Journaled)** | 4 KiB blocks, primary+backup CRC32 superblocks, `AFSJRNL1` WAL crash replay, extents + 128 B inline files/symlinks, POSIX `mode`/`uid`/`gid`, `mkfs`/`fsck` |
| **`FAT12/16/32`** (`fat.rs`, `fat_vol.rs`) | `0x55AA` + BPB | **R/W** (FAT16/32) | VFAT UTF-16 LFN, dual FAT updates, FAT32 `FSInfo`, UEFI ESP root support |
| **`NTFS 3.x`** (`ntfs.rs`) | `"NTFS    "` @ `0x03` | **R/O (Safe)** | Multi-run `$MFT`, USA fixup verification, `$VOLUME_NAME`, `$STANDARD_INFORMATION`, UTF-16LE `$FILE_NAME`, `$INDEX_ROOT` + `$INDEX_ALLOCATION` B-trees, resident & non-resident `$DATA` |
| **`ext4`** (`ext4.rs`) | `0xEF53` @ `0x438` | **R/W** (non-`metadata_csum`) | 1/2/4 KiB blocks, 32/64-bit BGDT, **Extent Tree (`0xF30A`)** + legacy indirect blocks, fast/block symlinks, POSIX permissions |

---

## 2. Artan File System (`AFS`) On-Disk Layout

```text
[ Block 0: Primary Superblock (CRC32) ]
[ Blocks 1..16: WAL Journal (AFSJRNL1 Header + 15x 4 KiB Payload Slots) ]
[ Block Allocation Bitmap (1 bit / 4 KiB block) ]
[ Inode Table (256 B/inode, per-inode CRC32, 8 direct extents or 128 B inline data) ]
[ Data Region (4 KiB blocks, UTF-8 8-byte-aligned directory records) ]
[ Last Block: Backup Superblock (CRC32) ]
```

- **Crash-Safe WAL Recovery:** Metadata transactions are staged into journal slots, committed with payload+header CRC32 and hardware `flush()`, checkpointed to home blocks, and cleared. Uncommitted transactions are safely discarded on mount; committed transactions are automatically replayed.
- **Primary System Disk (`192 MiB` Hybrid UEFI + Native AFS):** `build/artan-disk.img` (built by `scripts/lib/afs_disk.py`) pairs a UEFI ESP boot partition with a native journaled **AFS** root volume for all system packages, drivers, and user data.
- **Chunked Large-File & Rename Syscall (`SYS_FS_OP = 55`):** `STAT`, `RENAME`, `READ_RANGE`, and `WRITE_CHUNK` eliminate large-file copy freezes and power atomic `F2` inline renames in Desktop and File Manager.
- **Boot Self-Test:** `afs::self_test()` validates formatting, nested directories, symlinks, `chmod`, simulated post-commit power-loss WAL replay, and `fsck` on every boot.

---

## 3. Capabilities & Memory Hardening (Phase 20B)

- **`.artapp` Capability Model (`AppCapabilities`):** Every Ring 3 app is sandboxed to `/Data/Apps/{app.id}`, `/Data/Logs/{app.id}`, and `/Data/Temp` by default; `storage.write`, `network`, `audio`, `capture`, `camera` (`AppCapabilities::CAMERA = 1 << 15`), `process`, and `shell.exec` syscalls are gated in `syscall.rs` per manifest permissions.
- **Ring 3 ASLR:** Hardware-seeded CSPRNG (`crypto::rng`) randomizes each process's user stack (`16 MiB` window), heap (`64 MiB` window), and SHM (`64 MiB` window) virtual bases.
- **Hardware Guard Pages:** Both Ring 3 user stacks and the `0xFFFF_FFFF_B000_0000` guarded kernel stack pool place a permanently unmapped 4 KiB guard page beneath every stack.
- **Strict `W^X` Policy:** `elf_loader.rs` and `vmm::map_user_page_in` reject any Ring 3 mapping that is simultaneously Writable and Executable.

---

## 4. Phase 25A — Hardware Security Hardening, Runtime Permissions & Encrypted AFS Vault

- **`CR4.SMEP`, `CR4.SMAP` & `FSGSBASE`:** Supervisor Mode Execution Prevention and Supervisor Mode Access Prevention are enabled on all cores (with scoped `UserAccessGuard` `stac`/`clac` windows for validated user-pointer copies), alongside `FSGSBASE` and `IA32_KERNEL_GS_BASE` per-CPU state.
- **Interactive Runtime Permission Prompts & `AdminAuthMode`:** Capability-gated syscalls prompt the user via a `Layer 5` security dialog and persist per-app decisions in `/Data/System/permissions.cfg` (`perm` CLI). All administrator elevation dialogs honor the system-wide **`AdminAuthMode`** (`Password` vs `Confirm Only`, `uac` CLI / Settings -> Users -> Administrator Settings).
- **Encrypted AFS Home Vault (`kernel/src/fs/vault.rs`):** Optional transparent `PBKDF2-HMAC-SHA256` + `ChaCha20-Poly1305` authenticated encryption for `/Artan/Users/<user>/Vault/*` (`vault [status|init|unlock|lock|selftest]`), automatically zeroizing vault keys from memory on session lock or sign-out. `init_vault` refuses to overwrite an already-initialized `.vault.meta`, and VFS `read_file_range` / `write_file_chunk` / `rename` preserve path-bound AEAD sealing across chunked transfers and moves.
- **Salted `PBKDF2-HMAC-SHA256` User Passwords & SMP-Safe Privilege Guard (`kernel/src/security.rs`):** Local user accounts in `/Data/System/users.cfg` are hashed with per-user 16-byte CSPRNG salts and `PBKDF2-HMAC-SHA256` (`4096` iterations, `pbkdf2$<salt>$<dk>`) verified with constant-time comparison (`sha256::ct_eq`), with automatic migration from legacy hashes on login/elevation. Internal kernel writes via `with_system_write` use a per-CPU atomic nesting counter (`SYSTEM_WRITE_DEPTH[cpu]`) and RAII drop guard instead of a global boolean swap.
- **Syscall & Shell Hardening (`kernel/src/arch/syscall.rs`, `kernel/src/shell.rs`):**
  - Unprivileged Ring 3 reads of `/Data/System/users.cfg`, `/Data/System/vault*`, and `/Artan/Users/*/.vault.meta` are denied in `SYS_READ_FILE` and `SYS_FS_OP::READ_RANGE`.
  - `SYS_SYS_CONFIG` redacts GPS coordinates (`location_lat`/`lon`/`alt`/`preset`) for apps not permitted by `location::is_app_allowed`.
  - `SYS_INSTALL_APP` requires `AppCapabilities::STORAGE_APPS`; `SYS_FS_OP::JOB_CTL` requires trusted shell/filemanager identity or `STORAGE_WRITE`; `SYS_CAMERA_OP` checks existing `CAMERA`/`VIDEO_CAPTURE` capabilities before issuing a single permission prompt.
  - Shell `perm grant|revoke|reset` requires administrator clearance (`can_write_system()`), and `[SHELL] >` serial logging automatically redacts arguments for `passwd`, `useradd`, `login`, `sudo`, and `vault init|unlock|passwd|rekey`.

---

## 5. Shell Commands & Version `1.0.0.2701` (Phase 20C)

- `mount [list | <image> <mountpoint>]` / `unmount <mountpoint>` / `eject <mount|label|usb0>`
- `mkfs afs <image_path> [kib] [label]` / `fsck [repair | afs <mount|image>]`
- `stat <path>`, `chmod <octal> <path>`, `chown <user> <path>`, `ln -s <target> <link>`
- `secinfo`, `caps [pid]`, `perm [list|reset]`, `uac [password|confirm]`, `vault [status|init|unlock|lock|selftest]`, `ver` / `uname`
- Unified release version **`1.0.0.2701`** across `artan_shared`, kernel, locale packs, all 12 `.artdrv` drivers, and all **21 built-in `.artapp` packages** (18 GUI + 3 CLI).
