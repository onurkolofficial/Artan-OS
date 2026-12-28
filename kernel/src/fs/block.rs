//! # Unified Partition-Aware Block Device Layer (`kernel/src/fs/block.rs`)
//!
//! Phase 20A storage abstraction decoupling filesystem drivers (`AFS`, `FAT12/16/32`,
//! `NTFS`, `ext4`) from any single disk controller. Supports:
//! - Partition slices on physical **AHCI SATA**, **PCIe NVMe**, **Legacy ATA/IDE**,
//!   and **Live ISO RAM-Disk** devices,
//! - In-memory / loopback disk images (`MemImage`) for `mount <img_path> <mountpoint>`
//!   and runtime `mkfs afs` creation,
//! - Automatic MBR, 128-entry GPT (`EFI PART`), and raw superfloppy discovery with
//!   live filesystem signature detection (`AFS`, `FAT32`/`FAT16`/`FAT12`, `NTFS`, `ext4`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::ahci::{self, RootBackend, SECTOR_SIZE};
use crate::drivers::{ata_ide, nvme};

/// Physical or virtual disk controller backing a [`BlockDevice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskKind {
    Ahci,
    Nvme,
    AtaIde,
    LiveRam,
    MemImage,
    Usb(u8),
}

impl DiskKind {
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Ahci => "sata0",
            Self::Nvme => "nvme0",
            Self::AtaIde => "ide0",
            Self::LiveRam => "ramdisk0",
            Self::MemImage => "loop",
            Self::Usb(0) => "usb0",
            Self::Usb(1) => "usb1",
            Self::Usb(2) => "usb2",
            Self::Usb(3) => "usb3",
            Self::Usb(4) => "usb4",
            Self::Usb(5) => "usb5",
            Self::Usb(6) => "usb6",
            Self::Usb(_) => "usb7",
        }
    }

    pub const fn from_root_backend(b: RootBackend) -> Option<Self> {
        match b {
            RootBackend::Ahci => Some(Self::Ahci),
            RootBackend::Nvme => Some(Self::Nvme),
            RootBackend::AtaIde => Some(Self::AtaIde),
            RootBackend::LiveRam => Some(Self::LiveRam),
            RootBackend::None => None,
        }
    }
}

/// Filesystem signature identified by probing a partition's boot sector / superblock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedFs {
    Afs,
    Fat12,
    Fat16,
    Fat32,
    Ntfs,
    Ext4,
    Unknown,
}

#[allow(dead_code)]
impl DetectedFs {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Afs => "AFS",
            Self::Fat12 => "FAT12",
            Self::Fat16 => "FAT16",
            Self::Fat32 => "FAT32",
            Self::Ntfs => "NTFS",
            Self::Ext4 => "ext4",
            Self::Unknown => "Unknown",
        }
    }
}

/// Partition metadata yielded by [`scan_all_partitions`].
#[derive(Debug, Clone)]
pub struct DiscoveredPartition {
    pub disk: DiskKind,
    pub part_index: u8,
    pub start_lba: u64,
    pub sector_count: u64,
    pub fs_kind: DetectedFs,
    pub label_hint: String,
}

/// Sector- and byte-addressable block device handle (partition slice or memory image).
pub struct BlockDevice {
    pub kind: DiskKind,
    pub start_lba: u64,
    pub sector_count: u64,
    mem: Option<Vec<u8>>,
    pub source_path: Option<String>,
}

impl BlockDevice {
    /// Creates a partition-sliced block handle over a physical or Live RAM controller.
    pub fn from_partition(kind: DiskKind, start_lba: u64, sector_count: u64) -> Self {
        Self {
            kind,
            start_lba,
            sector_count,
            mem: None,
            source_path: None,
        }
    }

    /// Creates a loopback / in-memory block handle (aligned up to 512-byte sectors).
    pub fn from_mem(mut data: Vec<u8>, source_path: Option<String>) -> Self {
        let rem = data.len() % SECTOR_SIZE;
        if rem != 0 {
            data.resize(data.len() + (SECTOR_SIZE - rem), 0);
        }
        let sectors = (data.len() / SECTOR_SIZE) as u64;
        Self {
            kind: DiskKind::MemImage,
            start_lba: 0,
            sector_count: sectors,
            mem: Some(data),
            source_path,
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn total_sectors(&self) -> u64 {
        self.sector_count
    }

    #[inline]
    pub fn byte_len(&self) -> u64 {
        self.sector_count.saturating_mul(SECTOR_SIZE as u64)
    }

    #[inline]
    pub fn mem_bytes(&self) -> Option<&[u8]> {
        self.mem.as_deref()
    }

    /// Reads `count` 512-byte sectors starting at partition-relative `rel_lba`.
    pub fn read_sectors(
        &self,
        rel_lba: u64,
        count: usize,
        out: &mut [u8],
    ) -> Result<(), &'static str> {
        let need = count
            .checked_mul(SECTOR_SIZE)
            .ok_or("Block: read size overflow")?;
        if out.len() < need {
            return Err("Block: output buffer too small");
        }
        if count == 0 {
            return Ok(());
        }
        if rel_lba.saturating_add(count as u64) > self.sector_count {
            return Err("Block: sector read out of partition bounds");
        }

        if let Some(ref mem) = self.mem {
            let start = (rel_lba as usize).saturating_mul(SECTOR_SIZE);
            let end = start.saturating_add(need);
            if end > mem.len() {
                return Err("Block: memory image read out of bounds");
            }
            out[..need].copy_from_slice(&mem[start..end]);
            return Ok(());
        }

        let abs_lba = self
            .start_lba
            .checked_add(rel_lba)
            .ok_or("Block: LBA overflow")?;

        // Transfer in <= 128-sector (64 KiB) chunks (<= 8 sectors for USB BOT/SCSI).
        let max_chunk = if matches!(self.kind, DiskKind::Usb(_)) {
            8
        } else {
            ahci::MAX_SECTORS_PER_DMA
        };
        let mut done = 0usize;
        while done < count {
            let chunk = (count - done).min(max_chunk);
            let dst = &mut out[done * SECTOR_SIZE..(done + chunk) * SECTOR_SIZE];
            let lba = abs_lba + done as u64;
            match self.kind {
                DiskKind::Ahci => ahci::read_physical_sectors(lba, chunk, dst)?,
                DiskKind::Nvme => nvme::read_sectors(lba, chunk, dst)?,
                DiskKind::AtaIde => ata_ide::read_sectors(lba, chunk, dst)?,
                DiskKind::LiveRam => ahci::read_live_ram_sectors(lba, chunk, dst)?,
                DiskKind::Usb(idx) => {
                    crate::drivers::usb_xhci::msc_read_sectors(idx, lba, chunk, dst)?
                }
                DiskKind::MemImage => return Err("Block: missing memory buffer"),
            }
            done += chunk;
        }
        Ok(())
    }

    /// Writes `count` 512-byte sectors starting at partition-relative `rel_lba`.
    pub fn write_sectors(
        &mut self,
        rel_lba: u64,
        count: usize,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let need = count
            .checked_mul(SECTOR_SIZE)
            .ok_or("Block: write size overflow")?;
        if data.len() < need {
            return Err("Block: input buffer too small");
        }
        if count == 0 {
            return Ok(());
        }
        if rel_lba.saturating_add(count as u64) > self.sector_count {
            return Err("Block: sector write out of partition bounds");
        }

        if let Some(ref mut mem) = self.mem {
            let start = (rel_lba as usize).saturating_mul(SECTOR_SIZE);
            let end = start.saturating_add(need);
            if end > mem.len() {
                return Err("Block: memory image write out of bounds");
            }
            mem[start..end].copy_from_slice(&data[..need]);
            return Ok(());
        }

        let abs_lba = self
            .start_lba
            .checked_add(rel_lba)
            .ok_or("Block: LBA overflow")?;

        let max_chunk = if matches!(self.kind, DiskKind::Usb(_)) {
            8
        } else {
            ahci::MAX_SECTORS_PER_DMA
        };
        let mut done = 0usize;
        while done < count {
            let chunk = (count - done).min(max_chunk);
            let src = &data[done * SECTOR_SIZE..(done + chunk) * SECTOR_SIZE];
            let lba = abs_lba + done as u64;
            match self.kind {
                DiskKind::Ahci => ahci::write_physical_sectors(lba, chunk, src)?,
                DiskKind::Nvme => nvme::write_sectors(lba, chunk, src)?,
                DiskKind::AtaIde => ata_ide::write_sectors(lba, chunk, src)?,
                DiskKind::LiveRam => ahci::write_live_ram_sectors(lba, chunk, src)?,
                DiskKind::Usb(idx) => {
                    crate::drivers::usb_xhci::msc_write_sectors(idx, lba, chunk, src)?
                }
                DiskKind::MemImage => return Err("Block: missing memory buffer"),
            }
            done += chunk;
        }
        Ok(())
    }

    /// Reads an arbitrary byte slice at `byte_off` from the partition/image.
    pub fn read_bytes(&self, byte_off: u64, out: &mut [u8]) -> Result<(), &'static str> {
        if out.is_empty() {
            return Ok(());
        }
        let end = byte_off
            .checked_add(out.len() as u64)
            .ok_or("Block: byte offset overflow")?;
        if end > self.byte_len() {
            return Err("Block: byte read past end of partition");
        }
        if let Some(ref mem) = self.mem {
            out.copy_from_slice(&mem[byte_off as usize..end as usize]);
            return Ok(());
        }

        let mut cur_off = byte_off;
        let mut written = 0usize;
        let mut sec_buf = [0u8; SECTOR_SIZE];

        while written < out.len() {
            let lba = cur_off / (SECTOR_SIZE as u64);
            let in_sec = (cur_off % (SECTOR_SIZE as u64)) as usize;
            let remain = out.len() - written;

            if in_sec == 0 && remain >= SECTOR_SIZE {
                let full_secs = (remain / SECTOR_SIZE).min(ahci::MAX_SECTORS_PER_DMA);
                let chunk_bytes = full_secs * SECTOR_SIZE;
                self.read_sectors(lba, full_secs, &mut out[written..written + chunk_bytes])?;
                cur_off += chunk_bytes as u64;
                written += chunk_bytes;
            } else {
                self.read_sectors(lba, 1, &mut sec_buf)?;
                let take = (SECTOR_SIZE - in_sec).min(remain);
                out[written..written + take].copy_from_slice(&sec_buf[in_sec..in_sec + take]);
                cur_off += take as u64;
                written += take;
            }
        }
        Ok(())
    }

    /// Writes an arbitrary byte slice at `byte_off` using sector read-modify-write for partial edges.
    pub fn write_bytes(&mut self, byte_off: u64, data: &[u8]) -> Result<(), &'static str> {
        if data.is_empty() {
            return Ok(());
        }
        let end = byte_off
            .checked_add(data.len() as u64)
            .ok_or("Block: byte offset overflow")?;
        if end > self.byte_len() {
            return Err("Block: byte write past end of partition");
        }
        if let Some(ref mut mem) = self.mem {
            mem[byte_off as usize..end as usize].copy_from_slice(data);
            return Ok(());
        }

        let mut cur_off = byte_off;
        let mut done = 0usize;
        let mut sec_buf = [0u8; SECTOR_SIZE];

        while done < data.len() {
            let lba = cur_off / (SECTOR_SIZE as u64);
            let in_sec = (cur_off % (SECTOR_SIZE as u64)) as usize;
            let remain = data.len() - done;

            if in_sec == 0 && remain >= SECTOR_SIZE {
                let full_secs = (remain / SECTOR_SIZE).min(ahci::MAX_SECTORS_PER_DMA);
                let chunk_bytes = full_secs * SECTOR_SIZE;
                self.write_sectors(lba, full_secs, &data[done..done + chunk_bytes])?;
                cur_off += chunk_bytes as u64;
                done += chunk_bytes;
            } else {
                self.read_sectors(lba, 1, &mut sec_buf)?;
                let take = (SECTOR_SIZE - in_sec).min(remain);
                sec_buf[in_sec..in_sec + take].copy_from_slice(&data[done..done + take]);
                self.write_sectors(lba, 1, &sec_buf)?;
                cur_off += take as u64;
                done += take;
            }
        }
        Ok(())
    }

    /// Flushes underlying hardware write cache (or returns cleanly for RAM/MemImage).
    pub fn flush(&self) -> Result<(), &'static str> {
        match self.kind {
            DiskKind::Ahci => ahci::flush_physical(),
            DiskKind::Nvme => nvme::flush(),
            DiskKind::AtaIde => ata_ide::flush(),
            DiskKind::Usb(idx) => crate::drivers::usb_xhci::msc_flush(idx),
            DiskKind::LiveRam | DiskKind::MemImage => Ok(()),
        }
    }
}

#[inline]
fn le_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn le_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[inline]
fn le_u64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes([
        b[o],
        b[o + 1],
        b[o + 2],
        b[o + 3],
        b[o + 4],
        b[o + 5],
        b[o + 6],
        b[o + 7],
    ])
}

/// Probes the first 2 KiB of a partition/image and classifies its filesystem (`AFS`, `FAT*`, `NTFS`, `ext4`).
pub fn probe_fs_and_label(dev: &BlockDevice) -> (DetectedFs, String) {
    if dev.byte_len() < 2048 {
        return (DetectedFs::Unknown, String::new());
    }
    let mut head = [0u8; 2048];
    if dev.read_bytes(0, &mut head).is_err() {
        return (DetectedFs::Unknown, String::new());
    }

    // 1. Artan File System (`AFS`): `"ARTANFS1"` at byte 0.
    if &head[0..8] == b"ARTANFS1" {
        let label = extract_cstr(&head[120..152]);
        return (DetectedFs::Afs, label);
    }

    // 2. Linux ext4 / ext3 / ext2: superblock at offset `1024`, magic `0xEF53` at `1024 + 56`.
    if le_u16(&head, 1024 + 56) == 0xEF53 {
        let label = extract_cstr(&head[1024 + 120..1024 + 136]);
        return (DetectedFs::Ext4, label);
    }

    // 3. Microsoft NTFS 3.x: `"NTFS    "` OEM ID at offset 3 + `0x55AA` boot signature.
    if &head[3..11] == b"NTFS    " && head[510] == 0x55 && head[511] == 0xAA {
        let bps = le_u16(&head, 11);
        let spc = head[13];
        if bps >= 512 && bps.is_power_of_two() && spc != 0 {
            return (DetectedFs::Ntfs, String::new());
        }
    }

    // 4. FAT12 / FAT16 / FAT32 BPB check.
    if head[510] == 0x55 && head[511] == 0xAA {
        let jmp_ok = head[0] == 0xEB || head[0] == 0xE9;
        let bps = le_u16(&head, 11);
        let spc = head[13] as u32;
        let reserved = le_u16(&head, 14) as u32;
        let fats = head[16] as u32;
        if jmp_ok && bps == 512 && spc != 0 && spc.is_power_of_two() && reserved > 0 && (1..=2).contains(&fats) {
            let root_entries = le_u16(&head, 17) as u32;
            let tot16 = le_u16(&head, 19) as u32;
            let fat16 = le_u16(&head, 22) as u32;
            let tot32 = le_u32(&head, 32);
            let fat32 = le_u32(&head, 36);
            let fat_sz = if fat16 != 0 { fat16 } else { fat32 };
            let tot_sec = if tot16 != 0 { tot16 } else { tot32 };
            let root_secs = (root_entries * 32).div_ceil(512);
            if fat_sz > 0 && tot_sec > reserved + fats * fat_sz + root_secs {
                let data_secs = tot_sec - (reserved + fats * fat_sz + root_secs);
                let clusters = data_secs / spc;
                let (kind, lbl_off) = if clusters < 4085 {
                    (DetectedFs::Fat12, 43)
                } else if clusters < 65525 && fat16 != 0 {
                    (DetectedFs::Fat16, 43)
                } else {
                    (DetectedFs::Fat32, 71)
                };
                let label = core::str::from_utf8(&head[lbl_off..lbl_off + 11])
                    .unwrap_or("")
                    .trim()
                    .trim_matches('\0');
                return (kind, String::from(label));
            }
        }
    }

    (DetectedFs::Unknown, String::new())
}

fn extract_cstr(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from(core::str::from_utf8(&raw[..end]).unwrap_or("").trim())
}

fn scan_disk(kind: DiskKind, total_sectors: u64, out: &mut Vec<DiscoveredPartition>) {
    if total_sectors < 8 {
        return;
    }
    let whole = BlockDevice::from_partition(kind, 0, total_sectors);

    // 1. Try GPT header at LBA 1 (`EFI PART`).
    let mut sec1 = [0u8; SECTOR_SIZE];
    if whole.read_sectors(1, 1, &mut sec1).is_ok() && &sec1[0..8] == b"EFI PART" {
        let entry_lba = le_u64(&sec1, 72);
        let num_entries = le_u32(&sec1, 80).min(128);
        let entry_size = le_u32(&sec1, 84).clamp(128, 512) as usize;
        let per_sec = (SECTOR_SIZE / entry_size).max(1);
        let mut scanned = 0u32;
        let mut cur_lba = entry_lba;
        let mut ebuf = [0u8; SECTOR_SIZE];
        let mut pnum = 1u8;

        while scanned < num_entries {
            if whole.read_sectors(cur_lba, 1, &mut ebuf).is_err() {
                break;
            }
            for slot in 0..per_sec {
                if scanned >= num_entries {
                    break;
                }
                let off = slot * entry_size;
                let type_guid_nz = ebuf[off..off + 16].iter().any(|&b| b != 0);
                let first_lba = le_u64(&ebuf, off + 32);
                let last_lba = le_u64(&ebuf, off + 40);
                scanned += 1;

                if !type_guid_nz || first_lba == 0 || last_lba < first_lba || last_lba >= total_sectors {
                    continue;
                }
                let count = last_lba - first_lba + 1;
                let part_dev = BlockDevice::from_partition(kind, first_lba, count);
                let (fs_kind, mut label) = probe_fs_and_label(&part_dev);
                if label.is_empty() {
                    // Decode UTF-16LE GPT partition name (bytes 56..128) as label fallback!
                    let mut utf16 = Vec::new();
                    let mut i = 56;
                    while i + 1 < entry_size.min(128) {
                        let cu = le_u16(&ebuf, off + i);
                        if cu == 0 {
                            break;
                        }
                        utf16.push(cu);
                        i += 2;
                    }
                    if let Ok(decoded) = String::from_utf16(&utf16) {
                        label = String::from(decoded.trim());
                    }
                }
                if label.is_empty() {
                    label = format!("{}p{}", kind.short_name(), pnum);
                }
                out.push(DiscoveredPartition {
                    disk: kind,
                    part_index: pnum,
                    start_lba: first_lba,
                    sector_count: count,
                    fs_kind,
                    label_hint: label,
                });
                pnum = pnum.saturating_add(1);
            }
            cur_lba = cur_lba.saturating_add(1);
        }
        return;
    }

    // 2. Try MBR primary partition table (LBA 0, `0x1BE..0x1FE`).
    let mut sec0 = [0u8; SECTOR_SIZE];
    if whole.read_sectors(0, 1, &mut sec0).is_err() {
        return;
    }

    // Check raw superfloppy first only if LBA 0 directly carries AFS/ext4/NTFS/FAT without valid MBR partitions.
    let mut found_mbr = false;
    if sec0[510] == 0x55 && sec0[511] == 0xAA {
        for idx in 0..4u8 {
            let off = 0x1BE + (idx as usize) * 16;
            let ptype = sec0[off + 4];
            let start = le_u32(&sec0, off + 8) as u64;
            let count = le_u32(&sec0, off + 12) as u64;
            if ptype == 0 || ptype == 0xEE || start == 0 || count == 0 {
                continue;
            }
            if start.saturating_add(count) > total_sectors {
                continue;
            }
            found_mbr = true;
            let part_dev = BlockDevice::from_partition(kind, start, count);
            let (fs_kind, mut label) = probe_fs_and_label(&part_dev);
            if label.is_empty() {
                label = format!("{}p{}", kind.short_name(), idx + 1);
            }
            out.push(DiscoveredPartition {
                disk: kind,
                part_index: idx + 1,
                start_lba: start,
                sector_count: count,
                fs_kind,
                label_hint: label,
            });
        }
    }

    if !found_mbr {
        let (fs_kind, mut label) = probe_fs_and_label(&whole);
        if fs_kind != DetectedFs::Unknown {
            if label.is_empty() {
                label = String::from(kind.short_name());
            }
            out.push(DiscoveredPartition {
                disk: kind,
                part_index: 0,
                start_lba: 0,
                sector_count: total_sectors,
                fs_kind,
                label_hint: label,
            });
        }
    }
}

/// Scans a single physical or hot-plugged disk (e.g. `DiskKind::Usb(idx)`) for GPT/MBR/raw partitions.
pub fn scan_single_disk(kind: DiskKind, total_sectors: u64) -> Vec<DiscoveredPartition> {
    let mut out = Vec::new();
    scan_disk(kind, total_sectors, &mut out);
    out
}

/// Scans every detected physical storage controller (`AHCI`, `NVMe`, `ATA/IDE`) and
/// optionally `LiveRam` for MBR/GPT/raw partitions and probes each filesystem type.
pub fn scan_all_partitions() -> Vec<DiscoveredPartition> {
    let mut out = Vec::new();
    if let Some(d) = ahci::physical_disk_info() {
        scan_disk(DiskKind::Ahci, d.total_sectors, &mut out);
    }
    if let Some(n) = nvme::disk_info() {
        scan_disk(DiskKind::Nvme, n.total_sectors_512, &mut out);
    }
    if let Some(a) = ata_ide::disk_info() {
        scan_disk(DiskKind::AtaIde, a.total_sectors, &mut out);
    }
    if ahci::is_live_ram_disk() {
        let secs = ahci::live_ram_sectors();
        if secs > 0 {
            scan_disk(DiskKind::LiveRam, secs, &mut out);
        }
    }
    out
}
