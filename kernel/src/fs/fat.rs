//! # FAT12 / FAT16 / FAT32 Filesystem Driver (`kernel/src/fs/fat.rs`)
//!
//! Parses MBR / GPT / superfloppy boot sectors on the AHCI SATA block device
//! and mounts FAT12, FAT16, or FAT32 filesystems with full persistent write
//! support on FAT16 and FAT32 volumes.
//!
//! Supports:
//! - Automatic MBR, GPT Protective MBR, and raw superfloppy VBR detection.
//! - Classic 8.3 short names and case-preserving VFAT Long File Names (`LFN`, `0x0F`).
//! - Case-insensitive path traversal (`list_dir` and `read_file`).
//! - Persistent `write_file` (copy-on-write cluster chains + mirrored FAT updates),
//!   `create_dir` (`.` and `..` initialization + dynamic directory growth),
//!   and `remove` (LFN-aware slot reclamation + cluster chain deallocation).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::{
    ahci::{self, SECTOR_SIZE},
    rtc,
};
use crate::fs::{VfsDirEntry, VfsNodeKind};
use crate::sync::IrqSpinLock;

/// Maximum file size read or written in a single VFS call (`32 MiB`).
const MAX_FAT_FILE_BYTES: usize = 32 * 1024 * 1024;

/// Discovered FAT variant determined from total data cluster count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatType {
    Fat12,
    Fat16,
    Fat32 { root_cluster: u32 },
}

/// Public summary of the mounted FAT partition.
#[derive(Debug, Clone)]
pub struct FatMountInfo {
    pub partition_lba: u64,
    pub fat_type: FatType,
    pub bytes_per_cluster: usize,
    pub total_clusters: u32,
    pub free_clusters: u32,
    pub volume_label: String,
}

/// Internal mounted FAT volume parameters and allocation state.
struct FatVolume {
    partition_lba: u64,
    reserved_sectors: u32,
    num_fats: u32,
    fat_size_sectors: u32,
    root_dir_sectors: u32,
    first_data_sector: u64,
    sectors_per_cluster: u32,
    total_clusters: u32,
    free_clusters: u32,
    next_free_hint: u32,
    fsinfo_sector: Option<u16>,
    fat_type: FatType,
    volume_label: String,
}

/// Internal directory entry decoded during FAT directory iteration.
struct RawFatEntry {
    name: String,
    short11: [u8; 11],
    is_dir: bool,
    first_cluster: u32,
    size: usize,
    wrt_time: u16,
    wrt_date: u16,
    /// Byte offset of the first LFN slot (or `entry_offset` if no LFN precedes it).
    span_start_offset: usize,
    /// Byte offset of the 32-byte 8.3 short directory entry inside the directory table.
    entry_offset: usize,
}

#[inline]
fn le_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn le_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn le_u64(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

#[inline]
fn put_le_u16(buf: &mut [u8], off: usize, val: u16) {
    let b = val.to_le_bytes();
    buf[off] = b[0];
    buf[off + 1] = b[1];
}

#[inline]
fn put_le_u32(buf: &mut [u8], off: usize, val: u32) {
    let b = val.to_le_bytes();
    buf[off..off + 4].copy_from_slice(&b);
}

/// Heuristic check verifying whether a 512-byte sector contains a valid FAT BPB.
fn looks_like_fat_vbr(sec: &[u8; SECTOR_SIZE]) -> bool {
    if sec[510] != 0x55 || sec[511] != 0xAA {
        return false;
    }
    let jmp_ok = sec[0] == 0xEB || sec[0] == 0xE9;
    let bps = le_u16(sec, 11);
    let spc = sec[13];
    let reserved = le_u16(sec, 14);
    let fats = sec[16];

    jmp_ok && bps == 512 && spc != 0 && spc.is_power_of_two() && reserved > 0 && (1..=2).contains(&fats)
}

/// Scans the full GUID Partition Table (GPT Header at LBA 1, up to 128 partition entries)
/// and selects the best valid FAT12/FAT16/FAT32 volume (preferring `ARTAN*` labels, Basic Data, or ESP).
fn scan_gpt_for_fat_vbr() -> Option<(u64, [u8; SECTOR_SIZE])> {
    let mut hdr = [0u8; SECTOR_SIZE];
    if ahci::read_sector(1, &mut hdr).is_err() || &hdr[0..8] != b"EFI PART" {
        return None;
    }

    let entry_lba = le_u64(&hdr, 72);
    let num_entries = le_u32(&hdr, 80).min(128);
    let entry_size = le_u32(&hdr, 84).clamp(128, 512) as usize;
    let entries_per_sec = (SECTOR_SIZE / entry_size).max(1);

    const GUID_ESP: [u8; 16] = [
        0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9,
        0x3B,
    ];
    const GUID_BASIC_DATA: [u8; 16] = [
        0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99,
        0xC7,
    ];

    let mut fallback: Option<(u64, [u8; SECTOR_SIZE])> = None;
    let mut preferred: Option<(u64, [u8; SECTOR_SIZE])> = None;
    let mut scanned = 0u32;
    let mut cur_lba = entry_lba;
    let mut ebuf = [0u8; SECTOR_SIZE];

    while scanned < num_entries {
        if ahci::read_sector(cur_lba, &mut ebuf).is_err() {
            break;
        }
        for slot in 0..entries_per_sec {
            if scanned >= num_entries {
                break;
            }
            let off = slot * entry_size;
            let type_guid = &ebuf[off..off + 16];
            let first_lba = le_u64(&ebuf, off + 32);
            scanned += 1;

            if first_lba == 0 || !type_guid.iter().any(|&b| b != 0) {
                continue;
            }

            let mut vbr = [0u8; SECTOR_SIZE];
            if ahci::read_sector(first_lba, &mut vbr).is_ok() && looks_like_fat_vbr(&vbr) {
                let fat16 = le_u16(&vbr, 22);
                let label_off = if fat16 == 0 { 71 } else { 43 };
                let is_artan = vbr[label_off..label_off + 5].eq_ignore_ascii_case(b"ARTAN");
                if is_artan {
                    return Some((first_lba, vbr));
                }
                if type_guid == GUID_BASIC_DATA || type_guid == GUID_ESP {
                    if preferred.is_none() {
                        preferred = Some((first_lba, vbr));
                    }
                } else if fallback.is_none() {
                    fallback = Some((first_lba, vbr));
                }
            }
        }
        cur_lba = cur_lba.saturating_add(1);
    }

    preferred.or(fallback)
}

/// Inspects LBA 0/1 (full 128-entry GPT, standard MBR, or superfloppy) to locate the starting LBA of the FAT partition.
fn locate_fat_vbr_lba() -> Result<(u64, [u8; SECTOR_SIZE]), &'static str> {
    let mut sec0 = [0u8; SECTOR_SIZE];
    ahci::read_sector(0, &mut sec0)?;

    // 1. Check MBR / GPT Protective MBR entries (`0x1BE..0x1FE`) first.
    if sec0[510] == 0x55 && sec0[511] == 0xAA {
        let mut saw_gpt_protective = false;
        for idx in 0..4 {
            let off = 0x1BE + idx * 16;
            let part_type = sec0[off + 4];
            let start_lba = le_u32(&sec0, off + 8) as u64;
            let count = le_u32(&sec0, off + 12);

            if part_type == 0xEE {
                saw_gpt_protective = true;
                if let Some(hit) = scan_gpt_for_fat_vbr() {
                    return Ok(hit);
                }
            } else if part_type != 0 && start_lba > 0 && count > 0 {
                let mut vbr = [0u8; SECTOR_SIZE];
                if ahci::read_sector(start_lba, &mut vbr).is_ok() && looks_like_fat_vbr(&vbr) {
                    return Ok((start_lba, vbr));
                }
            }
        }
        if !saw_gpt_protective {
            if let Some(hit) = scan_gpt_for_fat_vbr() {
                return Ok(hit);
            }
        }
    }

    // 2. Fallback: LBA 0 itself is an unpartitioned superfloppy FAT volume.
    if looks_like_fat_vbr(&sec0) {
        return Ok((0, sec0));
    }

    Err("FAT: No valid FAT12/16/32 boot sector found on block device")
}

impl FatVolume {
    /// Parses BPB metadata from `vbr` at `partition_lba` and counts free clusters.
    fn from_vbr(partition_lba: u64, vbr: &[u8; SECTOR_SIZE]) -> Result<Self, &'static str> {
        let spc = vbr[13] as u32;
        let reserved = le_u16(vbr, 14) as u32;
        let num_fats = vbr[16] as u32;
        let root_entries = le_u16(vbr, 17) as u32;
        let tot16 = le_u16(vbr, 19) as u32;
        let fat16 = le_u16(vbr, 22) as u32;
        let tot32 = le_u32(vbr, 32);

        let total_sectors = if tot16 != 0 { tot16 } else { tot32 };
        let fat_size = if fat16 != 0 { fat16 } else { le_u32(vbr, 36) };
        if total_sectors == 0 || fat_size == 0 {
            return Err("FAT: Zero total_sectors or fat_size in BPB");
        }

        let root_dir_sectors = ((root_entries * 32) + 511) / 512;
        let first_data_sector = (reserved as u64)
            + (num_fats as u64) * (fat_size as u64)
            + (root_dir_sectors as u64);
        let data_sectors = (total_sectors as u64).saturating_sub(first_data_sector);
        let total_clusters = (data_sectors / (spc as u64)).min(0x0FFF_FFF0) as u32;

        let (fat_type, label_off, fsinfo_sector) = if fat16 == 0 || total_clusters >= 65_525 {
            let root_cluster = le_u32(vbr, 44);
            let fsi = le_u16(vbr, 48);
            let fsi_opt = if fsi > 0 && (fsi as u32) < reserved {
                Some(fsi)
            } else {
                None
            };
            (FatType::Fat32 { root_cluster }, 71usize, fsi_opt)
        } else if total_clusters >= 4_085 {
            (FatType::Fat16, 43usize, None)
        } else {
            (FatType::Fat12, 43usize, None)
        };

        let raw_label = core::str::from_utf8(&vbr[label_off..label_off + 11])
            .unwrap_or("ARTAN_OS")
            .trim();
        let volume_label = String::from(if raw_label.is_empty() {
            "ARTAN_OS"
        } else {
            raw_label
        });

        let mut vol = Self {
            partition_lba,
            reserved_sectors: reserved,
            num_fats,
            fat_size_sectors: fat_size,
            root_dir_sectors,
            first_data_sector,
            sectors_per_cluster: spc,
            total_clusters,
            free_clusters: 0,
            next_free_hint: 2,
            fsinfo_sector,
            fat_type,
            volume_label,
        };
        vol.recompute_free_clusters();
        Ok(vol)
    }

    /// Persists updated `free_clusters` and `next_free_hint` into the FAT32 `FSInfo` sector.
    fn sync_fsinfo(&self) {
        let Some(fsi_sec) = self.fsinfo_sector else {
            return;
        };
        let lba = self.partition_lba + (fsi_sec as u64);
        let mut sec = [0u8; SECTOR_SIZE];
        if ahci::read_sector(lba, &mut sec).is_err() {
            return;
        }
        if le_u32(&sec, 0) != 0x4161_5252
            || le_u32(&sec, 484) != 0x6141_7272
            || le_u32(&sec, 508) != 0xAA55_0000
        {
            return;
        }
        put_le_u32(&mut sec, 488, self.free_clusters);
        put_le_u32(&mut sec, 492, self.next_free_hint);
        let _ = ahci::write_sector(lba, &sec);
    }

    /// Loads `free_clusters` & `next_free_hint` in `O(1)` from FAT32 `FSInfo` (critical for `> 2 GiB` disks),
    /// falling back to a batched 4 KiB scan of FAT #0 when `FSInfo` is absent or marked unknown (`0xFFFFFFFF`).
    fn recompute_free_clusters(&mut self) {
        let max_cluster = self.total_clusters.saturating_add(2);

        if let (FatType::Fat32 { .. }, Some(fsi_sec)) = (self.fat_type, self.fsinfo_sector) {
            let mut sec = [0u8; SECTOR_SIZE];
            if ahci::read_sector(self.partition_lba + (fsi_sec as u64), &mut sec).is_ok()
                && le_u32(&sec, 0) == 0x4161_5252
                && le_u32(&sec, 484) == 0x6141_7272
                && le_u32(&sec, 508) == 0xAA55_0000
            {
                let fsi_free = le_u32(&sec, 488);
                let fsi_next = le_u32(&sec, 492);
                if fsi_free != 0xFFFF_FFFF && fsi_free <= self.total_clusters {
                    self.free_clusters = fsi_free;
                    self.next_free_hint = if fsi_next >= 2 && fsi_next < max_cluster {
                        fsi_next
                    } else {
                        2
                    };
                    return;
                }
            }
        }

        let fat_base_lba = self.partition_lba + (self.reserved_sectors as u64);
        let mut free_count = 0u32;
        let mut first_free: Option<u32> = None;

        match self.fat_type {
            FatType::Fat16 => {
                let mut chunk_buf = [0u8; SECTOR_SIZE * 8];
                let mut sec_idx = 0u32;
                while sec_idx < self.fat_size_sectors {
                    let count = (self.fat_size_sectors - sec_idx).min(8) as usize;
                    if ahci::read_sectors(
                        fat_base_lba + sec_idx as u64,
                        count,
                        &mut chunk_buf[..count * SECTOR_SIZE],
                    )
                    .is_err()
                    {
                        break;
                    }
                    let entries_in_chunk = (count * SECTOR_SIZE) / 2;
                    for i in 0..entries_in_chunk {
                        let cl = sec_idx * 256 + (i as u32);
                        if cl < 2 {
                            continue;
                        }
                        if cl >= max_cluster {
                            self.free_clusters = free_count;
                            if let Some(f) = first_free {
                                self.next_free_hint = f;
                            }
                            return;
                        }
                        if le_u16(&chunk_buf, i * 2) == 0 {
                            free_count += 1;
                            if first_free.is_none() {
                                first_free = Some(cl);
                            }
                        }
                    }
                    sec_idx += count as u32;
                }
            }
            FatType::Fat32 { .. } => {
                let mut chunk_buf = [0u8; SECTOR_SIZE * 8];
                let mut sec_idx = 0u32;
                while sec_idx < self.fat_size_sectors {
                    let count = (self.fat_size_sectors - sec_idx).min(8) as usize;
                    if ahci::read_sectors(
                        fat_base_lba + sec_idx as u64,
                        count,
                        &mut chunk_buf[..count * SECTOR_SIZE],
                    )
                    .is_err()
                    {
                        break;
                    }
                    let entries_in_chunk = (count * SECTOR_SIZE) / 4;
                    for i in 0..entries_in_chunk {
                        let cl = sec_idx * 128 + (i as u32);
                        if cl < 2 {
                            continue;
                        }
                        if cl >= max_cluster {
                            self.free_clusters = free_count;
                            if let Some(f) = first_free {
                                self.next_free_hint = f;
                            }
                            return;
                        }
                        if (le_u32(&chunk_buf, i * 4) & 0x0FFF_FFFF) == 0 {
                            free_count += 1;
                            if first_free.is_none() {
                                first_free = Some(cl);
                            }
                        }
                    }
                    sec_idx += count as u32;
                }
            }
            FatType::Fat12 => {}
        }

        self.free_clusters = free_count;
        if let Some(f) = first_free {
            self.next_free_hint = f;
        }
    }

    /// Converts data cluster number (`>= 2`) to its absolute 64-bit disk LBA.
    #[inline]
    fn cluster_to_lba(&self, cluster: u32) -> u64 {
        self.partition_lba
            + self.first_data_sector
            + ((cluster.saturating_sub(2) as u64) * (self.sectors_per_cluster as u64))
    }

    /// Returns the architectural End-Of-Chain (`EOC`) value for this FAT variant.
    #[inline]
    fn eoc_marker(&self) -> u32 {
        match self.fat_type {
            FatType::Fat12 => 0x0FFF,
            FatType::Fat16 => 0xFFFF,
            FatType::Fat32 { .. } => 0x0FFF_FFFF,
        }
    }

    /// Looks up the raw FAT entry for `cluster`.
    fn read_fat_entry(&self, cluster: u32) -> Result<u32, &'static str> {
        let fat_base_lba = self.partition_lba + (self.reserved_sectors as u64);

        match self.fat_type {
            FatType::Fat12 => {
                let byte_off = (cluster + (cluster / 2)) as usize;
                let sec_lba = fat_base_lba + (byte_off / SECTOR_SIZE) as u64;
                let in_sec = byte_off % SECTOR_SIZE;
                let mut two_secs = [0u8; SECTOR_SIZE * 2];
                ahci::read_sectors(sec_lba, 2, &mut two_secs)?;
                let raw = le_u16(&two_secs, in_sec);
                let val = if (cluster & 1) != 0 {
                    (raw >> 4) & 0x0FFF
                } else {
                    raw & 0x0FFF
                };
                Ok(val as u32)
            }
            FatType::Fat16 => {
                let byte_off = (cluster as usize) * 2;
                let sec_lba = fat_base_lba + (byte_off / SECTOR_SIZE) as u64;
                let in_sec = byte_off % SECTOR_SIZE;
                let mut sec = [0u8; SECTOR_SIZE];
                ahci::read_sector(sec_lba, &mut sec)?;
                Ok(le_u16(&sec, in_sec) as u32)
            }
            FatType::Fat32 { .. } => {
                let byte_off = (cluster as u64) * 4;
                let sec_lba = fat_base_lba + (byte_off / (SECTOR_SIZE as u64));
                let in_sec = (byte_off % (SECTOR_SIZE as u64)) as usize;
                let mut sec = [0u8; SECTOR_SIZE];
                ahci::read_sector(sec_lba, &mut sec)?;
                Ok(le_u32(&sec, in_sec) & 0x0FFF_FFFF)
            }
        }
    }

    /// Updates `cluster` across all mirrored FAT tables (`FAT #0 .. num_fats`) using 64-bit LBA arithmetic.
    fn write_fat_entry(&self, cluster: u32, value: u32) -> Result<(), &'static str> {
        match self.fat_type {
            FatType::Fat12 => Err("FAT12 write is not supported; format volume as FAT16 or FAT32"),
            FatType::Fat16 => {
                let byte_off = (cluster as u64) * 2;
                let sec_idx = byte_off / (SECTOR_SIZE as u64);
                let in_sec = (byte_off % (SECTOR_SIZE as u64)) as usize;

                for fat_idx in 0..self.num_fats {
                    let fat_lba = self.partition_lba
                        + (self.reserved_sectors as u64)
                        + (fat_idx as u64) * (self.fat_size_sectors as u64)
                        + sec_idx;
                    let mut sec = [0u8; SECTOR_SIZE];
                    ahci::read_sector(fat_lba, &mut sec)?;
                    put_le_u16(&mut sec, in_sec, value as u16);
                    ahci::write_sector(fat_lba, &sec)?;
                }
                Ok(())
            }
            FatType::Fat32 { .. } => {
                let byte_off = (cluster as u64) * 4;
                let sec_idx = byte_off / (SECTOR_SIZE as u64);
                let in_sec = (byte_off % (SECTOR_SIZE as u64)) as usize;

                for fat_idx in 0..self.num_fats {
                    let fat_lba = self.partition_lba
                        + (self.reserved_sectors as u64)
                        + (fat_idx as u64) * (self.fat_size_sectors as u64)
                        + sec_idx;
                    let mut sec = [0u8; SECTOR_SIZE];
                    ahci::read_sector(fat_lba, &mut sec)?;
                    let preserved = le_u32(&sec, in_sec) & 0xF000_0000;
                    put_le_u32(&mut sec, in_sec, preserved | (value & 0x0FFF_FFFF));
                    ahci::write_sector(fat_lba, &sec)?;
                }
                Ok(())
            }
        }
    }

    /// Looks up the next cluster in the FAT table, returning `None` on End-Of-Chain.
    fn next_cluster(&self, cluster: u32) -> Result<Option<u32>, &'static str> {
        let val = self.read_fat_entry(cluster)?;
        let eoc_min = match self.fat_type {
            FatType::Fat12 => 0x0FF8,
            FatType::Fat16 => 0xFFF8,
            FatType::Fat32 { .. } => 0x0FFF_FFF8,
        };
        if val >= eoc_min || val < 2 {
            Ok(None)
        } else {
            Ok(Some(val))
        }
    }

    /// Allocates a free cluster (`>= 2`), marks it `EOC` in all FATs, and zeroes its data sectors.
    fn alloc_zeroed_cluster(&mut self) -> Result<u32, &'static str> {
        if matches!(self.fat_type, FatType::Fat12) {
            return Err("FAT12 write is not supported");
        }

        let max_cluster = self.total_clusters + 2;
        let start = self.next_free_hint.clamp(2, max_cluster.saturating_sub(1));
        let mut probed = 0u32;
        let mut cand = start;

        let mut sec_cache_lba = u64::MAX;
        let mut sec_cache = [0u8; SECTOR_SIZE];
        let fat0_base = self.partition_lba + (self.reserved_sectors as u64);

        while probed < self.total_clusters {
            let is_free = match self.fat_type {
                FatType::Fat16 => {
                    let byte_off = (cand as usize) * 2;
                    let lba = fat0_base + (byte_off / SECTOR_SIZE) as u64;
                    if lba != sec_cache_lba {
                        ahci::read_sector(lba, &mut sec_cache)?;
                        sec_cache_lba = lba;
                    }
                    le_u16(&sec_cache, byte_off % SECTOR_SIZE) == 0
                }
                FatType::Fat32 { .. } => {
                    let byte_off = (cand as u64) * 4;
                    let lba = fat0_base + (byte_off / (SECTOR_SIZE as u64));
                    if lba != sec_cache_lba {
                        ahci::read_sector(lba, &mut sec_cache)?;
                        sec_cache_lba = lba;
                    }
                    (le_u32(&sec_cache, (byte_off % (SECTOR_SIZE as u64)) as usize) & 0x0FFF_FFFF) == 0
                }
                FatType::Fat12 => false,
            };

            if is_free {
                self.write_fat_entry(cand, self.eoc_marker())?;
                let zero_buf = vec![0u8; (self.sectors_per_cluster as usize) * SECTOR_SIZE];
                ahci::write_sectors(
                    self.cluster_to_lba(cand),
                    self.sectors_per_cluster as usize,
                    &zero_buf,
                )?;

                self.free_clusters = self.free_clusters.saturating_sub(1);
                self.next_free_hint = if cand + 1 < max_cluster { cand + 1 } else { 2 };
                return Ok(cand);
            }

            cand += 1;
            if cand >= max_cluster {
                cand = 2;
            }
            probed += 1;
        }

        Err("FAT: Disk is full (no free clusters remaining)")
    }

    /// Frees every cluster in the chain starting at `start_cluster`.
    fn free_cluster_chain(&mut self, start_cluster: u32) -> Result<(), &'static str> {
        if start_cluster < 2 {
            return Ok(());
        }

        let mut curr = Some(start_cluster);
        let mut guard_steps = 0u32;
        while let Some(c) = curr {
            if guard_steps > self.total_clusters + 4 {
                return Err("FAT: Circular cluster chain during free");
            }
            guard_steps += 1;

            let next = self.next_cluster(c)?;
            self.write_fat_entry(c, 0)?;
            self.free_clusters = (self.free_clusters + 1).min(self.total_clusters);
            if c < self.next_free_hint {
                self.next_free_hint = c;
            }
            curr = next;
        }
        Ok(())
    }

    /// Allocates a new cluster chain and writes `data` into it, rolling back on failure.
    fn write_data_chain(&mut self, data: &[u8]) -> Result<u32, &'static str> {
        if data.is_empty() {
            return Ok(0);
        }

        let cluster_bytes = (self.sectors_per_cluster as usize) * SECTOR_SIZE;
        let needed = (data.len() + cluster_bytes - 1) / cluster_bytes;
        let mut chain: Vec<u32> = Vec::with_capacity(needed);
        let mut cluster_buf = vec![0u8; cluster_bytes];

        for idx in 0..needed {
            let new_c = match self.alloc_zeroed_cluster() {
                Ok(c) => c,
                Err(e) => {
                    for &prev in &chain {
                        let _ = self.write_fat_entry(prev, 0);
                    }
                    return Err(e);
                }
            };

            let start_off = idx * cluster_bytes;
            let copy_len = (data.len() - start_off).min(cluster_bytes);
            cluster_buf.fill(0);
            cluster_buf[..copy_len].copy_from_slice(&data[start_off..start_off + copy_len]);

            if let Err(e) = ahci::write_sectors(
                self.cluster_to_lba(new_c),
                self.sectors_per_cluster as usize,
                &cluster_buf,
            ) {
                let _ = self.write_fat_entry(new_c, 0);
                for &prev in &chain {
                    let _ = self.write_fat_entry(prev, 0);
                }
                return Err(e);
            }

            if let Some(&prev) = chain.last() {
                self.write_fat_entry(prev, new_c)?;
            }
            chain.push(new_c);
        }

        Ok(chain[0])
    }

    /// Reads an entire cluster chain starting at `start_cluster` up to `max_bytes`.
    fn read_cluster_chain(&self, start_cluster: u32, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
        if start_cluster < 2 || max_bytes == 0 {
            return Ok(Vec::new());
        }

        let cluster_bytes = (self.sectors_per_cluster as usize) * SECTOR_SIZE;
        let mut out = Vec::new();
        let mut cluster_buf = vec![0u8; cluster_bytes];
        let mut curr = Some(start_cluster);
        let mut guard_steps = 0u32;

        while let Some(c) = curr {
            if guard_steps > self.total_clusters + 4 {
                return Err("FAT: Detected circular cluster chain");
            }
            guard_steps += 1;

            let lba = self.cluster_to_lba(c);
            ahci::read_sectors(lba, self.sectors_per_cluster as usize, &mut cluster_buf)?;

            let remaining = max_bytes.saturating_sub(out.len());
            let take = remaining.min(cluster_bytes);
            out.extend_from_slice(&cluster_buf[..take]);
            if out.len() >= max_bytes {
                break;
            }

            curr = self.next_cluster(c)?;
        }

        Ok(out)
    }

    /// Reads the raw directory byte table for either the root directory (`None`) or a subdirectory cluster.
    fn read_dir_table(&self, dir_cluster: Option<u32>) -> Result<Vec<u8>, &'static str> {
        match (dir_cluster, self.fat_type) {
            (None, FatType::Fat12 | FatType::Fat16) => {
                let root_lba = self.partition_lba
                    + (self.reserved_sectors + self.num_fats * self.fat_size_sectors) as u64;
                let total_bytes = (self.root_dir_sectors as usize) * SECTOR_SIZE;
                let mut buf = vec![0u8; total_bytes];
                ahci::read_sectors(root_lba, self.root_dir_sectors as usize, &mut buf)?;
                Ok(buf)
            }
            (None, FatType::Fat32 { root_cluster }) => {
                self.read_cluster_chain(root_cluster, 512 * 1024)
            }
            (Some(cluster), _) => self.read_cluster_chain(cluster, 512 * 1024),
        }
    }

    /// Writes an updated directory byte table back to either the fixed root region or a cluster chain.
    fn write_dir_table(&mut self, dir_cluster: Option<u32>, raw_bytes: &[u8]) -> Result<(), &'static str> {
        let head_cluster = match (dir_cluster, self.fat_type) {
            (None, FatType::Fat12) => return Err("FAT12 write is not supported"),
            (None, FatType::Fat16) => {
                let root_lba = self.partition_lba
                    + (self.reserved_sectors + self.num_fats * self.fat_size_sectors) as u64;
                let max_bytes = (self.root_dir_sectors as usize) * SECTOR_SIZE;
                if raw_bytes.len() > max_bytes {
                    return Err("FAT16 root directory table is full");
                }
                let mut buf = vec![0u8; max_bytes];
                buf[..raw_bytes.len()].copy_from_slice(raw_bytes);
                return ahci::write_sectors(root_lba, self.root_dir_sectors as usize, &buf);
            }
            (None, FatType::Fat32 { root_cluster }) => root_cluster,
            (Some(cluster), _) => cluster,
        };

        if head_cluster < 2 {
            return Err("FAT: Invalid directory cluster (< 2)");
        }

        // Gather existing cluster chain for this directory.
        let mut chain = Vec::new();
        let mut curr = Some(head_cluster);
        let mut guard = 0u32;
        while let Some(c) = curr {
            if guard > self.total_clusters + 4 {
                return Err("FAT: Circular directory cluster chain");
            }
            guard += 1;
            chain.push(c);
            curr = self.next_cluster(c)?;
        }

        let cluster_bytes = (self.sectors_per_cluster as usize) * SECTOR_SIZE;
        let needed = ((raw_bytes.len() + cluster_bytes - 1) / cluster_bytes).max(1);

        while chain.len() < needed {
            let new_c = self.alloc_zeroed_cluster()?;
            if let Some(&last) = chain.last() {
                self.write_fat_entry(last, new_c)?;
            }
            chain.push(new_c);
        }

        let mut cluster_buf = vec![0u8; cluster_bytes];
        for (idx, &c) in chain.iter().take(needed).enumerate() {
            let off = idx * cluster_bytes;
            let len = raw_bytes.len().saturating_sub(off).min(cluster_bytes);
            cluster_buf.fill(0);
            if len > 0 {
                cluster_buf[..len].copy_from_slice(&raw_bytes[off..off + len]);
            }
            ahci::write_sectors(
                self.cluster_to_lba(c),
                self.sectors_per_cluster as usize,
                &cluster_buf,
            )?;
        }

        Ok(())
    }

    /// Parses 32-byte FAT directory entries (supporting VFAT LFN and 8.3 short names).
    fn parse_directory(&self, raw_bytes: &[u8]) -> Vec<RawFatEntry> {
        let mut entries = Vec::new();
        let mut lfn_parts: [String; 20] = core::array::from_fn(|_| String::new());
        let mut lfn_max_seq = 0usize;
        let mut lfn_span_start: Option<usize> = None;

        let mut offset = 0usize;
        while offset + 32 <= raw_bytes.len() {
            let cur_off = offset;
            let ent = &raw_bytes[cur_off..cur_off + 32];
            offset += 32;

            if ent[0] == 0x00 {
                break;
            }
            if ent[0] == 0xE5 {
                lfn_max_seq = 0;
                lfn_span_start = None;
                continue;
            }

            let attr = ent[11];
            if attr == 0x0F {
                let seq = (ent[0] & 0x1F) as usize;
                if (ent[0] & 0x40) != 0 || lfn_span_start.is_none() {
                    for slot in lfn_parts.iter_mut() {
                        slot.clear();
                    }
                    lfn_max_seq = seq.min(20);
                    lfn_span_start = Some(cur_off);
                }
                if (1..=20).contains(&seq) {
                    lfn_parts[seq - 1] = extract_lfn_part(ent);
                    if seq > lfn_max_seq {
                        lfn_max_seq = seq;
                    }
                }
                continue;
            }

            // Skip Volume ID labels (`attr & 0x08`).
            if (attr & 0x08) != 0 {
                lfn_max_seq = 0;
                lfn_span_start = None;
                continue;
            }

            let span_start = lfn_span_start.unwrap_or(cur_off);
            lfn_span_start = None;

            let mut short11 = [0u8; 11];
            short11.copy_from_slice(&ent[0..11]);

            let name = if lfn_max_seq > 0 {
                let mut full = String::new();
                for part in lfn_parts.iter().take(lfn_max_seq) {
                    full.push_str(part);
                }
                lfn_max_seq = 0;
                full
            } else {
                format_short_83_name(&short11)
            };

            if name == "." || name == ".." || name.is_empty() {
                continue;
            }

            let is_dir = (attr & 0x10) != 0;
            let lo = le_u16(ent, 26) as u32;
            let hi = le_u16(ent, 20) as u32;
            let first_cluster = match self.fat_type {
                FatType::Fat32 { .. } => (hi << 16) | lo,
                FatType::Fat12 | FatType::Fat16 => lo,
            };
            let size = le_u32(ent, 28) as usize;
            let wrt_time = le_u16(ent, 22);
            let wrt_date = le_u16(ent, 24);

            entries.push(RawFatEntry {
                name,
                short11,
                is_dir,
                first_cluster,
                size,
                wrt_time,
                wrt_date,
                span_start_offset: span_start,
                entry_offset: cur_off,
            });
        }

        entries
    }

    /// Resolves a relative directory path (`""`, `"System/ui"`) to its starting cluster (`None` = Root).
    fn resolve_dir_cluster(&self, rel_path: &str) -> Result<Option<u32>, &'static str> {
        let mut curr_cluster: Option<u32> = None;

        for comp in rel_path.split('/').filter(|s| !s.is_empty()) {
            let raw = self.read_dir_table(curr_cluster)?;
            let list = self.parse_directory(&raw);
            let found = list
                .into_iter()
                .find(|e| e.name.eq_ignore_ascii_case(comp))
                .ok_or("Directory component not found on FAT disk")?;
            if !found.is_dir {
                return Err("Path component is a file, not a directory");
            }
            curr_cluster = Some(found.first_cluster);
        }

        Ok(curr_cluster)
    }

    /// Ensures every directory component in `rel_dir_path` exists on disk, creating missing ones.
    fn ensure_dir_chain(&mut self, rel_dir_path: &str) -> Result<Option<u32>, &'static str> {
        let mut curr_cluster: Option<u32> = None;

        for comp in rel_dir_path.split('/').filter(|s| !s.is_empty()) {
            let raw = self.read_dir_table(curr_cluster)?;
            let list = self.parse_directory(&raw);
            if let Some(found) = list.iter().find(|e| e.name.eq_ignore_ascii_case(comp)) {
                if !found.is_dir {
                    return Err("Path component is a file, not a directory");
                }
                curr_cluster = Some(found.first_cluster);
            } else {
                let created = self.create_subdir_in(curr_cluster, comp)?;
                curr_cluster = Some(created);
            }
        }

        Ok(curr_cluster)
    }

    /// Allocates a new subdirectory inside `parent_cluster`, initializes `.` and `..`, and links it.
    fn create_subdir_in(
        &mut self,
        parent_cluster: Option<u32>,
        dir_name: &str,
    ) -> Result<u32, &'static str> {
        validate_entry_name(dir_name)?;

        let mut parent_raw = self.read_dir_table(parent_cluster)?;
        let existing = self.parse_directory(&parent_raw);
        if let Some(found) = existing.iter().find(|e| e.name.eq_ignore_ascii_case(dir_name)) {
            if found.is_dir {
                return Ok(found.first_cluster);
            }
            return Err("A file with that name already exists");
        }

        let new_cluster = self.alloc_zeroed_cluster()?;

        // Initialize `.` and `..` 32-byte records inside `new_cluster`.
        let cluster_bytes = (self.sectors_per_cluster as usize) * SECTOR_SIZE;
        let mut sub_buf = vec![0u8; cluster_bytes];
        let (fat_date, fat_time) = encode_current_fat_datetime();
        // `.` points to `new_cluster`
        sub_buf[0..11].copy_from_slice(b".          ");
        sub_buf[11] = 0x10;
        put_le_u16(&mut sub_buf[0..32], 14, fat_time);
        put_le_u16(&mut sub_buf[0..32], 16, fat_date);
        put_le_u16(&mut sub_buf[0..32], 22, fat_time);
        put_le_u16(&mut sub_buf[0..32], 24, fat_date);
        write_entry_cluster(&mut sub_buf[0..32], self.fat_type, new_cluster);

        // `..` points to `0` when parent is Root (per Microsoft FAT spec), else `parent_cluster`.
        let dotdot_cluster = parent_cluster.unwrap_or(0);
        sub_buf[32..43].copy_from_slice(b"..         ");
        sub_buf[43] = 0x10;
        put_le_u16(&mut sub_buf[32..64], 14, fat_time);
        put_le_u16(&mut sub_buf[32..64], 16, fat_date);
        put_le_u16(&mut sub_buf[32..64], 22, fat_time);
        put_le_u16(&mut sub_buf[32..64], 24, fat_date);
        write_entry_cluster(&mut sub_buf[32..64], self.fat_type, dotdot_cluster);

        if let Err(e) = ahci::write_sectors(
            self.cluster_to_lba(new_cluster),
            self.sectors_per_cluster as usize,
            &sub_buf,
        ) {
            let _ = self.free_cluster_chain(new_cluster);
            return Err(e);
        }

        let records = build_dir_records(dir_name, 0x10, new_cluster, 0, self.fat_type, &existing);
        let can_grow = !(parent_cluster.is_none() && matches!(self.fat_type, FatType::Fat16));
        if let Err(e) = insert_dir_records(&mut parent_raw, &records, cluster_bytes, can_grow) {
            let _ = self.free_cluster_chain(new_cluster);
            return Err(e);
        }

        if let Err(e) = self.write_dir_table(parent_cluster, &parent_raw) {
            let _ = self.free_cluster_chain(new_cluster);
            return Err(e);
        }

        Ok(new_cluster)
    }

    fn list_dir(&self, rel_path: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
        let cluster = self.resolve_dir_cluster(rel_path)?;
        let raw = self.read_dir_table(cluster)?;
        let parsed = self.parse_directory(&raw);

        Ok(parsed
            .into_iter()
            .map(|e| VfsDirEntry {
                name: e.name,
                kind: if e.is_dir {
                    VfsNodeKind::Directory
                } else {
                    VfsNodeKind::File
                },
                size: e.size,
            })
            .collect())
    }

    fn read_file(&self, rel_path: &str) -> Result<Vec<u8>, &'static str> {
        let trimmed = rel_path.trim_matches('/');
        if trimmed.is_empty() {
            return Err("Cannot read FAT root directory as a file");
        }

        let (parent_path, file_name) = match trimmed.rfind('/') {
            Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
            None => ("", trimmed),
        };

        let dir_cluster = self.resolve_dir_cluster(parent_path)?;
        let raw = self.read_dir_table(dir_cluster)?;
        let list = self.parse_directory(&raw);

        let target = list
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(file_name))
            .ok_or("File not found on FAT volume")?;
        if target.is_dir {
            return Err("Target path on FAT volume is a directory");
        }
        if target.size > MAX_FAT_FILE_BYTES {
            return Err("File exceeds 8 MiB FAT limit");
        }
        if target.size == 0 || target.first_cluster < 2 {
            return Ok(Vec::new());
        }

        let mut bytes = self.read_cluster_chain(target.first_cluster, target.size)?;
        bytes.truncate(target.size);
        Ok(bytes)
    }

    /// Writes `data` to `rel_path` on the FAT volume using copy-on-write cluster replacement.
    fn write_file(&mut self, rel_path: &str, data: &[u8]) -> Result<(), &'static str> {
        if data.len() > MAX_FAT_FILE_BYTES {
            return Err("Payload exceeds 8 MiB FAT write limit");
        }

        let trimmed = rel_path.trim_matches('/');
        if trimmed.is_empty() {
            return Err("Cannot overwrite FAT root directory");
        }

        let (parent_path, file_name) = match trimmed.rfind('/') {
            Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
            None => ("", trimmed),
        };
        validate_entry_name(file_name)?;

        let dir_cluster = self.ensure_dir_chain(parent_path)?;
        let mut dir_raw = self.read_dir_table(dir_cluster)?;
        let existing = self.parse_directory(&dir_raw);

        if let Some(found) = existing.iter().find(|e| e.name.eq_ignore_ascii_case(file_name)) {
            if found.is_dir {
                return Err("Cannot overwrite a directory with a file");
            }

            // Copy-on-write: allocate and populate the new data chain BEFORE freeing old clusters.
            let new_first_cluster = self.write_data_chain(data)?;
            let old_first_cluster = found.first_cluster;

            let (fat_date, fat_time) = encode_current_fat_datetime();
            let ent_slice = &mut dir_raw[found.entry_offset..found.entry_offset + 32];
            ent_slice[11] = 0x20; // Archive attribute
            put_le_u16(ent_slice, 18, fat_date); // Last access date
            put_le_u16(ent_slice, 22, fat_time); // Last write time
            put_le_u16(ent_slice, 24, fat_date); // Last write date
            write_entry_cluster(ent_slice, self.fat_type, new_first_cluster);
            put_le_u32(ent_slice, 28, data.len() as u32);

            if let Err(e) = self.write_dir_table(dir_cluster, &dir_raw) {
                let _ = self.free_cluster_chain(new_first_cluster);
                return Err(e);
            }

            if old_first_cluster >= 2 {
                let _ = self.free_cluster_chain(old_first_cluster);
            }
            self.sync_fsinfo();
            ahci::flush()?;
            return Ok(());
        }

        // Creating a brand-new file in `dir_cluster`.
        let new_first_cluster = self.write_data_chain(data)?;
        let records = build_dir_records(
            file_name,
            0x20,
            new_first_cluster,
            data.len() as u32,
            self.fat_type,
            &existing,
        );
        let cluster_bytes = (self.sectors_per_cluster as usize) * SECTOR_SIZE;
        let can_grow = !(dir_cluster.is_none() && matches!(self.fat_type, FatType::Fat16));

        if let Err(e) = insert_dir_records(&mut dir_raw, &records, cluster_bytes, can_grow) {
            let _ = self.free_cluster_chain(new_first_cluster);
            return Err(e);
        }
        if let Err(e) = self.write_dir_table(dir_cluster, &dir_raw) {
            let _ = self.free_cluster_chain(new_first_cluster);
            return Err(e);
        }

        self.sync_fsinfo();
        ahci::flush()?;
        Ok(())
    }

    /// Creates a directory chain at `rel_path` on the FAT volume.
    fn create_dir(&mut self, rel_path: &str) -> Result<(), &'static str> {
        let trimmed = rel_path.trim_matches('/');
        if trimmed.is_empty() {
            return Ok(());
        }
        let _ = self.ensure_dir_chain(trimmed)?;
        self.sync_fsinfo();
        ahci::flush()?;
        Ok(())
    }

    /// Removes a file or empty directory at `rel_path` from the FAT volume.
    fn remove(&mut self, rel_path: &str) -> Result<(), &'static str> {
        let trimmed = rel_path.trim_matches('/');
        if trimmed.is_empty() {
            return Err("Cannot remove root directory '/'");
        }

        let (parent_path, target_name) = match trimmed.rfind('/') {
            Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
            None => ("", trimmed),
        };

        let dir_cluster = self.resolve_dir_cluster(parent_path)?;
        let mut dir_raw = self.read_dir_table(dir_cluster)?;
        let existing = self.parse_directory(&dir_raw);

        let target = existing
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(target_name))
            .ok_or("File or directory not found")?;

        if target.is_dir && target.first_cluster >= 2 {
            let child_raw = self.read_dir_table(Some(target.first_cluster))?;
            let children = self.parse_directory(&child_raw);
            let non_keep = children
                .iter()
                .any(|c| !c.name.eq_ignore_ascii_case(".keep"));
            if non_keep {
                return Err("Directory is not empty");
            }
            // Also free any hidden `.keep` cluster inside an otherwise empty directory.
            for c in &children {
                if c.first_cluster >= 2 {
                    let _ = self.free_cluster_chain(c.first_cluster);
                }
            }
        }

        // Mark all LFN slots + the 8.3 slot as deleted (`0xE5`).
        let mut slot = target.span_start_offset;
        while slot <= target.entry_offset && slot + 32 <= dir_raw.len() {
            dir_raw[slot] = 0xE5;
            slot += 32;
        }

        let old_cluster = target.first_cluster;
        self.write_dir_table(dir_cluster, &dir_raw)?;
        if old_cluster >= 2 {
            self.free_cluster_chain(old_cluster)?;
        }
        self.sync_fsinfo();
        ahci::flush()?;
        Ok(())
    }
}

/// Validates a single FAT filename component prior to creation.
fn validate_entry_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name == "." || name == ".." {
        return Err("Invalid filename");
    }
    if name.len() > 120 {
        return Err("Filename exceeds 120 characters");
    }
    if name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err("Filename contains illegal FAT character");
    }
    Ok(())
}

/// Writes `first_cluster` into a 32-byte 8.3 directory entry (`lo` at `26`, `hi` at `20` on FAT32).
fn write_entry_cluster(entry32: &mut [u8], fat_type: FatType, first_cluster: u32) {
    put_le_u16(entry32, 26, (first_cluster & 0xFFFF) as u16);
    let hi = match fat_type {
        FatType::Fat32 { .. } => ((first_cluster >> 16) & 0xFFFF) as u16,
        FatType::Fat12 | FatType::Fat16 => 0,
    };
    put_le_u16(entry32, 20, hi);
}

/// Computes the 8-bit VFAT Long File Name checksum over an 11-byte 8.3 short name.
fn lfn_checksum(short11: &[u8; 11]) -> u8 {
    let mut sum = 0u8;
    for &b in short11 {
        sum = sum.rotate_right(1).wrapping_add(b);
    }
    sum
}

/// Returns `true` if `ch` is valid unquoted uppercase 8.3 ASCII.
fn is_clean_83_char(ch: char) -> bool {
    ch.is_ascii_uppercase() || ch.is_ascii_digit() || matches!(ch, '_' | '-' | '$' | '~' | '!')
}

/// Generates a unique `8.3` short name and indicates whether VFAT LFN entries are required.
fn make_short_83(name: &str, existing: &[RawFatEntry]) -> ([u8; 11], bool) {
    let trimmed = name.trim_matches(|c| c == ' ' || c == '.');
    let (raw_stem, raw_ext, extra_dots) = match trimmed.rfind('.') {
        Some(0) | None => (trimmed, "", false),
        Some(pos) => {
            let s = &trimmed[..pos];
            let e = &trimmed[pos + 1..];
            (s, e, s.contains('.'))
        }
    };

    let exact_fits = !extra_dots
        && !raw_stem.is_empty()
        && raw_stem.len() <= 8
        && raw_ext.len() <= 3
        && raw_stem.chars().all(is_clean_83_char)
        && raw_ext.chars().all(is_clean_83_char)
        && trimmed == name;

    if exact_fits {
        let mut cand = [b' '; 11];
        for (i, b) in raw_stem.bytes().enumerate() {
            cand[i] = b;
        }
        for (i, b) in raw_ext.bytes().enumerate() {
            cand[8 + i] = b;
        }
        if !existing.iter().any(|e| e.short11 == cand) {
            return (cand, false);
        }
    }

    // Build sanitized uppercase stem + extension for `STEM~N.EXT` alias alongside VFAT LFN.
    let mut clean_stem = String::new();
    for ch in raw_stem.chars() {
        if clean_stem.len() >= 6 {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
            clean_stem.push(ch.to_ascii_uppercase());
        }
    }
    if clean_stem.is_empty() {
        clean_stem.push_str("ARTAN");
    }

    let mut clean_ext = String::new();
    for ch in raw_ext.chars() {
        if clean_ext.len() >= 3 {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') {
            clean_ext.push(ch.to_ascii_uppercase());
        }
    }

    for n in 1..=999u16 {
        let suffix = format!("~{}", n);
        let max_stem = 8usize.saturating_sub(suffix.len());
        let prefix_len = clean_stem.len().min(max_stem);
        let full_stem = format!("{}{}", &clean_stem[..prefix_len], suffix);

        let mut cand = [b' '; 11];
        for (i, b) in full_stem.bytes().take(8).enumerate() {
            cand[i] = b;
        }
        for (i, b) in clean_ext.bytes().take(3).enumerate() {
            cand[8 + i] = b;
        }
        if !existing.iter().any(|e| e.short11 == cand) {
            return (cand, true);
        }
    }

    (*b"ARTAN~99DAT", true)
}

/// Encodes VFAT LFN 32-byte entries (if needed) followed by the 32-byte 8.3 short entry.
fn build_dir_records(
    name: &str,
    attr: u8,
    first_cluster: u32,
    size: u32,
    fat_type: FatType,
    existing: &[RawFatEntry],
) -> Vec<u8> {
    let (short11, need_lfn) = make_short_83(name, existing);
    let mut out = Vec::new();

    if need_lfn {
        let utf16: Vec<u16> = name.encode_utf16().collect();
        let num_lfn = ((utf16.len() + 12) / 13).max(1);
        let chk = lfn_checksum(&short11);
        const OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

        for seq in (1..=num_lfn).rev() {
            let mut lfn = [0xFFu8; 32];
            lfn[0] = (seq as u8) | if seq == num_lfn { 0x40 } else { 0x00 };
            lfn[11] = 0x0F; // VFAT LFN attribute
            lfn[12] = 0x00; // Type = 0
            lfn[13] = chk;
            lfn[26] = 0x00;
            lfn[27] = 0x00;

            let base_char = (seq - 1) * 13;
            for (k, &off) in OFFSETS.iter().enumerate() {
                let char_idx = base_char + k;
                let code: u16 = if char_idx < utf16.len() {
                    utf16[char_idx]
                } else if char_idx == utf16.len() {
                    0x0000
                } else {
                    0xFFFF
                };
                put_le_u16(&mut lfn, off, code);
            }
            out.extend_from_slice(&lfn);
        }
    }

    let (fat_date, fat_time) = encode_current_fat_datetime();
    let mut short_ent = [0u8; 32];
    short_ent[0..11].copy_from_slice(&short11);
    short_ent[11] = attr;
    put_le_u16(&mut short_ent, 14, fat_time); // Creation time
    put_le_u16(&mut short_ent, 16, fat_date); // Creation date
    put_le_u16(&mut short_ent, 18, fat_date); // Last access date
    put_le_u16(&mut short_ent, 22, fat_time); // Last write time
    put_le_u16(&mut short_ent, 24, fat_date); // Last write date
    write_entry_cluster(&mut short_ent, fat_type, first_cluster);
    put_le_u32(&mut short_ent, 28, if (attr & 0x10) != 0 { 0 } else { size });
    out.extend_from_slice(&short_ent);

    out
}

/// Finds `records.len() / 32` contiguous unused directory slots (growing `dir_raw` if allowed) and writes `records`.
fn insert_dir_records(
    dir_raw: &mut Vec<u8>,
    records: &[u8],
    cluster_bytes: usize,
    can_grow: bool,
) -> Result<(), &'static str> {
    let needed_slots = records.len() / 32;

    loop {
        let total_slots = dir_raw.len() / 32;
        let mut run_start = 0usize;
        let mut run_len = 0usize;
        let mut hit_end_marker = false;

        for slot in 0..total_slots {
            let b0 = dir_raw[slot * 32];
            if hit_end_marker || b0 == 0x00 || b0 == 0xE5 {
                if b0 == 0x00 {
                    hit_end_marker = true;
                }
                if run_len == 0 {
                    run_start = slot;
                }
                run_len += 1;
                if run_len >= needed_slots {
                    let byte_pos = run_start * 32;
                    dir_raw[byte_pos..byte_pos + records.len()].copy_from_slice(records);
                    return Ok(());
                }
            } else {
                run_len = 0;
            }
        }

        if !can_grow {
            return Err("FAT16 fixed root directory has no free entry slots");
        }
        dir_raw.resize(dir_raw.len() + cluster_bytes, 0u8);
    }
}

/// Extracts up to 13 UTF-16LE characters from a single 32-byte VFAT LFN entry.
fn extract_lfn_part(ent: &[u8]) -> String {
    const OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    let mut s = String::new();
    for &off in &OFFSETS {
        let code = le_u16(ent, off);
        if code == 0x0000 || code == 0xFFFF {
            break;
        }
        let ch = char::from_u32(code as u32).unwrap_or('?');
        s.push(ch);
    }
    s
}

/// Formats an 11-byte 8.3 short directory name (`"KERNEL  ELF"` -> `"KERNEL.ELF"`).
fn format_short_83_name(raw11: &[u8]) -> String {
    let mut stem = String::new();
    for &b in &raw11[0..8] {
        if b != b' ' {
            let c = if b == 0x05 { 0xE5 } else { b };
            stem.push(c as char);
        }
    }

    let mut ext = String::new();
    for &b in &raw11[8..11] {
        if b != b' ' {
            ext.push(b as char);
        }
    }

    if ext.is_empty() {
        stem
    } else {
        let mut full = stem;
        full.push('.');
        full.push_str(&ext);
        full
    }
}

static FAT_MOUNT: IrqSpinLock<Option<FatVolume>> = IrqSpinLock::new(None);

/// Probes the AHCI disk and mounts the discovered FAT12/16/32 partition.
pub fn init() -> Result<FatMountInfo, &'static str> {
    let (part_lba, vbr) = locate_fat_vbr_lba()?;
    let vol = FatVolume::from_vbr(part_lba, &vbr)?;
    let info = FatMountInfo {
        partition_lba: vol.partition_lba,
        fat_type: vol.fat_type,
        bytes_per_cluster: (vol.sectors_per_cluster as usize) * SECTOR_SIZE,
        total_clusters: vol.total_clusters,
        free_clusters: vol.free_clusters,
        volume_label: vol.volume_label.clone(),
    };
    *FAT_MOUNT.lock() = Some(vol);
    Ok(info)
}

/// Returns `true` if a writable FAT16/FAT32 volume is currently mounted.
pub fn is_writable_mounted() -> bool {
    let guard = FAT_MOUNT.lock();
    matches!(
        guard.as_ref().map(|v| v.fat_type),
        Some(FatType::Fat16 | FatType::Fat32 { .. })
    )
}

/// Returns metadata about the mounted FAT volume, if available.
pub fn mount_info() -> Option<FatMountInfo> {
    let guard = FAT_MOUNT.lock();
    let vol = guard.as_ref()?;
    Some(FatMountInfo {
        partition_lba: vol.partition_lba,
        fat_type: vol.fat_type,
        bytes_per_cluster: (vol.sectors_per_cluster as usize) * SECTOR_SIZE,
        total_clusters: vol.total_clusters,
        free_clusters: vol.free_clusters,
        volume_label: vol.volume_label.clone(),
    })
}

/// Lists directory contents at `rel_path` inside the mounted FAT volume.
pub fn list_dir(rel_path: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
    let guard = FAT_MOUNT.lock();
    let vol = guard.as_ref().ok_or("FAT volume is not mounted")?;
    vol.list_dir(rel_path)
}

/// Reads an entire file at `rel_path` from the mounted FAT volume.
pub fn read_file(rel_path: &str) -> Result<Vec<u8>, &'static str> {
    let guard = FAT_MOUNT.lock();
    let vol = guard.as_ref().ok_or("FAT volume is not mounted")?;
    vol.read_file(rel_path)
}

/// Persistently creates or overwrites `rel_path` on the mounted FAT16/FAT32 volume.
pub fn write_file(rel_path: &str, data: &[u8]) -> Result<(), &'static str> {
    let mut guard = FAT_MOUNT.lock();
    let vol = guard.as_mut().ok_or("FAT volume is not mounted")?;
    vol.write_file(rel_path, data)
}

/// Persistently creates a directory (and any missing parents) on the mounted FAT16/FAT32 volume.
pub fn create_dir(rel_path: &str) -> Result<(), &'static str> {
    let mut guard = FAT_MOUNT.lock();
    let vol = guard.as_mut().ok_or("FAT volume is not mounted")?;
    vol.create_dir(rel_path)
}

/// Persistently removes a file or empty directory from the mounted FAT16/FAT32 volume.
pub fn remove(rel_path: &str) -> Result<(), &'static str> {
    let mut guard = FAT_MOUNT.lock();
    let vol = guard.as_mut().ok_or("FAT volume is not mounted")?;
    vol.remove(rel_path)
}

/// Encodes the current local `RtcDateTime` into standard 16-bit FAT `(date, time)` words.
fn encode_current_fat_datetime() -> (u16, u16) {
    let dt = rtc::now_local();
    let yr = dt.year.clamp(1980, 2107) - 1980;
    let fat_date = (yr << 9) | ((dt.month.clamp(1, 12) as u16) << 5) | (dt.day.clamp(1, 31) as u16);
    let fat_time = ((dt.hour.min(23) as u16) << 11)
        | ((dt.minute.min(59) as u16) << 5)
        | ((dt.second.min(59) as u16) / 2);
    (fat_date, fat_time)
}

/// Decodes 16-bit FAT `(wrt_date, wrt_time)` words into `(year, month, day, hour, minute, second)`.
fn decode_fat_datetime(fat_date: u16, fat_time: u16) -> Option<(u16, u8, u8, u8, u8, u8)> {
    if fat_date == 0 {
        return None;
    }
    let year = 1980 + ((fat_date >> 9) & 0x7F);
    let month = ((fat_date >> 5) & 0x0F) as u8;
    let day = (fat_date & 0x1F) as u8;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let hour = ((fat_time >> 11) & 0x1F).min(23) as u8;
    let minute = ((fat_time >> 5) & 0x3F).min(59) as u8;
    let second = (((fat_time & 0x1F) * 2).min(59)) as u8;
    Some((year, month, day, hour, minute, second))
}

/// Reads the last-modified `(year, month, day, hour, minute, second)` recorded in the FAT directory entry of `rel_path`.
pub fn modified_timestamp(rel_path: &str) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let guard = FAT_MOUNT.lock();
    let vol = guard.as_ref()?;
    let trimmed = rel_path.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let (parent_path, name) = match trimmed.rfind('/') {
        Some(pos) => (&trimmed[..pos], &trimmed[pos + 1..]),
        None => ("", trimmed),
    };
    let dir_cluster = vol.resolve_dir_cluster(parent_path).ok()?;
    let raw = vol.read_dir_table(dir_cluster).ok()?;
    let list = vol.parse_directory(&raw);
    let found = list.into_iter().find(|e| e.name.eq_ignore_ascii_case(name))?;
    decode_fat_datetime(found.wrt_date, found.wrt_time)
}

/// Flushes FAT32 `FSInfo` metadata and underlying block device write caches if mounted.
pub fn sync() -> Result<(), &'static str> {
    let guard = FAT_MOUNT.lock();
    if let Some(vol) = guard.as_ref() {
        vol.sync_fsinfo();
        ahci::flush()
    } else {
        Ok(())
    }
}

/// Comprehensive FAT16/FAT32 structural integrity report returned by [`audit_and_repair`].
#[derive(Debug, Clone)]
pub struct FatAuditReport {
    pub volume_label: String,
    pub fat_kind: &'static str,
    pub bytes_per_cluster: usize,
    pub total_clusters: u32,
    pub allocated_clusters: u32,
    pub free_clusters: u32,
    pub bad_clusters: u32,
    pub dirs_checked: u32,
    pub files_checked: u32,
    pub fat_mirror_mismatches: u32,
    pub fat_mirrors_repaired: u32,
    pub broken_chains: u32,
    pub cross_linked_clusters: u32,
    pub orphaned_clusters: u32,
    pub orphaned_reclaimed: u32,
}

impl FatAuditReport {
    /// Returns `true` when zero unfixed filesystem anomalies remain.
    pub const fn is_healthy(&self) -> bool {
        self.fat_mirror_mismatches == self.fat_mirrors_repaired
            && self.broken_chains == 0
            && self.cross_linked_clusters == 0
            && self.orphaned_clusters == self.orphaned_reclaimed
    }
}

impl FatVolume {
    #[inline]
    fn bad_cluster_marker(&self) -> u32 {
        match self.fat_type {
            FatType::Fat12 => 0x0FF7,
            FatType::Fat16 => 0xFFF7,
            FatType::Fat32 { .. } => 0x0FFF_FFF7,
        }
    }

    #[inline]
    fn eoc_min_marker(&self) -> u32 {
        match self.fat_type {
            FatType::Fat12 => 0x0FF8,
            FatType::Fat16 => 0xFFF8,
            FatType::Fat32 { .. } => 0x0FFF_FFF8,
        }
    }

    #[inline]
    fn decode_fat_entry_from_buf(&self, fat_buf: &[u8], cluster: u32) -> u32 {
        match self.fat_type {
            FatType::Fat12 => {
                let off = (cluster + (cluster / 2)) as usize;
                if off + 1 >= fat_buf.len() {
                    return 0;
                }
                let raw = le_u16(fat_buf, off);
                if (cluster & 1) != 0 {
                    ((raw >> 4) & 0x0FFF) as u32
                } else {
                    (raw & 0x0FFF) as u32
                }
            }
            FatType::Fat16 => {
                let off = (cluster as usize) * 2;
                if off + 1 >= fat_buf.len() {
                    return 0;
                }
                le_u16(fat_buf, off) as u32
            }
            FatType::Fat32 { .. } => {
                let off = (cluster as usize) * 4;
                if off + 3 >= fat_buf.len() {
                    return 0;
                }
                le_u32(fat_buf, off) & 0x0FFF_FFFF
            }
        }
    }

    fn audit_and_repair(&mut self, repair: bool) -> Result<FatAuditReport, &'static str> {
        let fat_kind = match self.fat_type {
            FatType::Fat12 => "FAT12",
            FatType::Fat16 => "FAT16",
            FatType::Fat32 { .. } => "FAT32",
        };
        let can_write = repair && !matches!(self.fat_type, FatType::Fat12);
        let fat_sectors = (self.fat_size_sectors as usize).min(2048);
        let fat0_lba = self.partition_lba + (self.reserved_sectors as u64);

        let mut fat0 = vec![0u8; fat_sectors * SECTOR_SIZE];
        let mut sec_buf = [0u8; SECTOR_SIZE];
        for s in 0..fat_sectors {
            ahci::read_sector(fat0_lba + s as u64, &mut sec_buf)?;
            fat0[s * SECTOR_SIZE..(s + 1) * SECTOR_SIZE].copy_from_slice(&sec_buf);
        }

        // 1. Compare FAT #1 mirror against FAT #0 (and resync if repair requested).
        let mut fat_mirror_mismatches = 0u32;
        let mut fat_mirrors_repaired = 0u32;
        if self.num_fats >= 2 {
            let fat1_lba = fat0_lba + (self.fat_size_sectors as u64);
            let mut sec1 = [0u8; SECTOR_SIZE];
            for s in 0..fat_sectors {
                ahci::read_sector(fat1_lba + s as u64, &mut sec1)?;
                let expected = &fat0[s * SECTOR_SIZE..(s + 1) * SECTOR_SIZE];
                if sec1 != expected {
                    fat_mirror_mismatches += 1;
                    if can_write {
                        let mut fixed = [0u8; SECTOR_SIZE];
                        fixed.copy_from_slice(expected);
                        if ahci::write_sector(fat1_lba + s as u64, &fixed).is_ok() {
                            fat_mirrors_repaired += 1;
                        }
                    }
                }
            }
        }

        // 2. Tally FAT table cluster states.
        let max_c = (self.total_clusters + 2).min(131_072);
        let bad_marker = self.bad_cluster_marker();
        let eoc_min = self.eoc_min_marker();
        let mut allocated_clusters = 0u32;
        let mut free_clusters = 0u32;
        let mut bad_clusters = 0u32;

        for c in 2..max_c {
            let v = self.decode_fat_entry_from_buf(&fat0, c);
            if v == 0 {
                free_clusters += 1;
            } else if v == bad_marker {
                bad_clusters += 1;
            } else {
                allocated_clusters += 1;
            }
        }

        // 3. Walk the entire directory tree to verify every cluster chain & find cross-links/orphans.
        let mut ref_count = vec![0u8; max_c as usize];
        let mut dirs_checked = 0u32;
        let mut files_checked = 0u32;
        let mut broken_chains = 0u32;
        let mut cross_linked_clusters = 0u32;

        let mut dir_stack: Vec<(Option<u32>, u8)> = Vec::new();
        match self.fat_type {
            FatType::Fat32 { root_cluster } => {
                // Mark FAT32 root directory cluster chain as referenced before descending.
                let mut cur = root_cluster;
                let mut steps = 0u32;
                while cur >= 2 && cur < max_c && steps < max_c {
                    steps += 1;
                    if ref_count[cur as usize] > 0 {
                        cross_linked_clusters += 1;
                        break;
                    }
                    ref_count[cur as usize] = 1;
                    let next = self.decode_fat_entry_from_buf(&fat0, cur);
                    if next >= eoc_min {
                        break;
                    } else if next < 2 || next >= max_c {
                        broken_chains += 1;
                        break;
                    }
                    cur = next;
                }
                dir_stack.push((Some(root_cluster), 0));
            }
            FatType::Fat12 | FatType::Fat16 => {
                dir_stack.push((None, 0));
            }
        }

        while let Some((dir_cl, depth)) = dir_stack.pop() {
            if depth > 24 {
                continue;
            }
            dirs_checked += 1;
            let raw_dir = match self.read_dir_table(dir_cl) {
                Ok(d) => d,
                Err(_) => {
                    broken_chains += 1;
                    continue;
                }
            };
            let entries = self.parse_directory(&raw_dir);
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                if ent.is_dir {
                    if ent.first_cluster >= 2 && ent.first_cluster < max_c {
                        let already_seen = ref_count[ent.first_cluster as usize] > 0;
                        let mut cur = ent.first_cluster;
                        let mut steps = 0u32;
                        while cur >= 2 && cur < max_c && steps < max_c {
                            steps += 1;
                            if ref_count[cur as usize] > 0 {
                                cross_linked_clusters += 1;
                                break;
                            }
                            ref_count[cur as usize] = 1;
                            let next = self.decode_fat_entry_from_buf(&fat0, cur);
                            if next >= eoc_min {
                                break;
                            } else if next < 2 || next >= max_c {
                                broken_chains += 1;
                                break;
                            }
                            cur = next;
                        }
                        if !already_seen {
                            dir_stack.push((Some(ent.first_cluster), depth + 1));
                        }
                    } else if ent.first_cluster != 0 {
                        broken_chains += 1;
                    }
                } else {
                    files_checked += 1;
                    if ent.first_cluster >= 2 && ent.first_cluster < max_c {
                        let mut cur = ent.first_cluster;
                        let mut steps = 0u32;
                        while cur >= 2 && cur < max_c && steps < max_c {
                            steps += 1;
                            if ref_count[cur as usize] > 0 {
                                cross_linked_clusters += 1;
                                break;
                            }
                            ref_count[cur as usize] = 1;
                            let next = self.decode_fat_entry_from_buf(&fat0, cur);
                            if next >= eoc_min {
                                break;
                            } else if next < 2 || next >= max_c {
                                broken_chains += 1;
                                break;
                            }
                            cur = next;
                        }
                    } else if ent.first_cluster != 0 {
                        broken_chains += 1;
                    }
                }
            }
        }

        // 4. Identify (and optionally reclaim) orphaned allocated clusters unreferenced by any directory entry.
        let mut orphaned_clusters = 0u32;
        let mut orphaned_reclaimed = 0u32;
        for c in 2..max_c {
            let v = self.decode_fat_entry_from_buf(&fat0, c);
            if v != 0 && v != bad_marker && ref_count[c as usize] == 0 {
                orphaned_clusters += 1;
                if can_write && self.write_fat_entry(c, 0).is_ok() {
                    orphaned_reclaimed += 1;
                    free_clusters += 1;
                    allocated_clusters = allocated_clusters.saturating_sub(1);
                }
            }
        }

        self.free_clusters = free_clusters;
        if can_write && (fat_mirrors_repaired > 0 || orphaned_reclaimed > 0) {
            let _ = ahci::flush();
        }

        Ok(FatAuditReport {
            volume_label: self.volume_label.clone(),
            fat_kind,
            bytes_per_cluster: (self.sectors_per_cluster as usize) * SECTOR_SIZE,
            total_clusters: self.total_clusters,
            allocated_clusters,
            free_clusters,
            bad_clusters,
            dirs_checked,
            files_checked,
            fat_mirror_mismatches,
            fat_mirrors_repaired,
            broken_chains,
            cross_linked_clusters,
            orphaned_clusters,
            orphaned_reclaimed,
        })
    }
}

/// Runs a full FAT16/FAT32 volume integrity audit (FAT mirrors, cluster chains, cross-links, orphans).
/// When `repair == true`, resyncs FAT mirrors and reclaims orphaned clusters cleanly on disk.
pub fn audit_and_repair(repair: bool) -> Result<FatAuditReport, &'static str> {
    let mut guard = FAT_MOUNT.lock();
    let vol = guard.as_mut().ok_or("FAT volume is not mounted")?;
    vol.audit_and_repair(repair)
}
