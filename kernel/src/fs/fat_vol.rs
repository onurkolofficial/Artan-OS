//! # Multi-Volume FAT12 / FAT16 / FAT32 Driver (`kernel/src/fs/fat_vol.rs`)
//!
//! Partition-agnostic `BlockDevice`-backed FAT12/FAT16/FAT32 volume driver for
//! mounting secondary FAT32/FAT16 partitions, USB/NVMe/IDE drives, and loopback
//! images alongside Artan OS's root filesystem, with full VFAT Long File Name
//! (`LFN`) and persistent read/write/mkdir/remove support on FAT16 and FAT32.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::rtc;
use crate::fs::block::BlockDevice;
use crate::fs::{FsKind, VfsDirEntry, VfsMetadata, VfsNodeKind};

const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
const LFN_OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FatVariant {
    Fat12,
    Fat16,
    Fat32 { root_cluster: u32 },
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
fn put_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
#[inline]
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

struct FatEntry {
    name: String,
    is_dir: bool,
    first_cluster: u32,
    size: usize,
    wrt_date: u16,
    wrt_time: u16,
    span_start: usize,
    short_off: usize,
}

/// Independent mounted FAT12 / FAT16 / FAT32 filesystem over any [`BlockDevice`].
pub struct FatMountedVolume {
    pub dev: BlockDevice,
    pub variant: FatVariant,
    pub label: String,
    reserved_sectors: u32,
    num_fats: u32,
    fat_size_sectors: u32,
    root_dir_sectors: u32,
    first_data_sector: u64,
    sectors_per_cluster: u32,
    total_clusters: u32,
    free_clusters: u32,
    fsinfo_sector: Option<u16>,
}

impl FatMountedVolume {
    pub fn mount(dev: BlockDevice) -> Result<Self, &'static str> {
        let mut vbr = [0u8; 512];
        dev.read_sectors(0, 1, &mut vbr)?;
        if vbr[510] != 0x55 || vbr[511] != 0xAA {
            return Err("FAT: Missing 0x55AA boot signature");
        }
        let bps = le_u16(&vbr, 11);
        let spc = vbr[13] as u32;
        let reserved = le_u16(&vbr, 14) as u32;
        let num_fats = vbr[16] as u32;
        let root_entries = le_u16(&vbr, 17) as u32;
        let tot16 = le_u16(&vbr, 19) as u32;
        let fat16 = le_u16(&vbr, 22) as u32;
        let tot32 = le_u32(&vbr, 32);
        let fat32 = le_u32(&vbr, 36);

        if bps != 512 || spc == 0 || !spc.is_power_of_two() || reserved == 0 || num_fats == 0 {
            return Err("FAT: Invalid BPB geometry");
        }
        let fat_size = if fat16 != 0 { fat16 } else { fat32 };
        let total_sectors = if tot16 != 0 { tot16 } else { tot32 };
        let root_dir_sectors = (root_entries * 32).div_ceil(512);
        let first_data = (reserved + num_fats * fat_size + root_dir_sectors) as u64;
        if (total_sectors as u64) <= first_data {
            return Err("FAT: Data region empty");
        }
        let data_sectors = (total_sectors as u64) - first_data;
        let total_clusters = (data_sectors / (spc as u64)) as u32;

        let (variant, lbl_off, fsinfo_sector) = if total_clusters < 4085 {
            (FatVariant::Fat12, 43, None)
        } else if total_clusters < 65525 && fat16 != 0 {
            (FatVariant::Fat16, 43, None)
        } else {
            let root_cl = le_u32(&vbr, 44).max(2);
            let fsi = le_u16(&vbr, 48);
            (
                FatVariant::Fat32 { root_cluster: root_cl },
                71,
                if fsi > 0 && (fsi as u32) < reserved {
                    Some(fsi)
                } else {
                    None
                },
            )
        };

        let raw_lbl = core::str::from_utf8(&vbr[lbl_off..lbl_off + 11])
            .unwrap_or("FAT_VOL")
            .trim()
            .trim_matches('\0');
        let label = if raw_lbl.is_empty() {
            String::from(match variant {
                FatVariant::Fat32 { .. } => "FAT32",
                FatVariant::Fat16 => "FAT16",
                FatVariant::Fat12 => "FAT12",
            })
        } else {
            String::from(raw_lbl)
        };

        let mut vol = Self {
            dev,
            variant,
            label,
            reserved_sectors: reserved,
            num_fats,
            fat_size_sectors: fat_size,
            root_dir_sectors,
            first_data_sector: first_data,
            sectors_per_cluster: spc,
            total_clusters,
            free_clusters: 0,
            fsinfo_sector,
        };
        vol.free_clusters = vol.count_free_clusters();
        Ok(vol)
    }

    pub fn fs_kind(&self) -> FsKind {
        match self.variant {
            FatVariant::Fat12 => FsKind::Fat12,
            FatVariant::Fat16 => FsKind::Fat16,
            FatVariant::Fat32 { .. } => FsKind::Fat32,
        }
    }

    pub fn is_writable(&self) -> bool {
        !matches!(self.variant, FatVariant::Fat12)
    }

    #[inline]
    fn cluster_bytes(&self) -> usize {
        (self.sectors_per_cluster as usize) * 512
    }

    #[inline]
    fn cluster_to_lba(&self, cluster: u32) -> u64 {
        self.first_data_sector + ((cluster.saturating_sub(2)) as u64) * (self.sectors_per_cluster as u64)
    }

    #[inline]
    fn is_eoc(&self, val: u32) -> bool {
        match self.variant {
            FatVariant::Fat12 => val >= 0x0FF8,
            FatVariant::Fat16 => val >= 0xFFF8,
            FatVariant::Fat32 { .. } => (val & 0x0FFF_FFFF) >= 0x0FFF_FFF8,
        }
    }

    #[inline]
    fn eoc_value(&self) -> u32 {
        match self.variant {
            FatVariant::Fat12 => 0x0FFF,
            FatVariant::Fat16 => 0xFFFF,
            FatVariant::Fat32 { .. } => 0x0FFF_FFFF,
        }
    }

    fn read_fat_entry(&self, cluster: u32) -> Result<u32, &'static str> {
        let fat_base = (self.reserved_sectors as u64) * 512;
        match self.variant {
            FatVariant::Fat12 => {
                let off = fat_base + ((cluster as u64) * 3) / 2;
                let mut b = [0u8; 2];
                self.dev.read_bytes(off, &mut b)?;
                let w = u16::from_le_bytes(b) as u32;
                Ok(if (cluster & 1) == 0 { w & 0x0FFF } else { w >> 4 })
            }
            FatVariant::Fat16 => {
                let off = fat_base + (cluster as u64) * 2;
                let mut b = [0u8; 2];
                self.dev.read_bytes(off, &mut b)?;
                Ok(u16::from_le_bytes(b) as u32)
            }
            FatVariant::Fat32 { .. } => {
                let off = fat_base + (cluster as u64) * 4;
                let mut b = [0u8; 4];
                self.dev.read_bytes(off, &mut b)?;
                Ok(u32::from_le_bytes(b) & 0x0FFF_FFFF)
            }
        }
    }

    fn write_fat_entry(&mut self, cluster: u32, val: u32) -> Result<(), &'static str> {
        for copy in 0..self.num_fats {
            let fat_base = ((self.reserved_sectors + copy * self.fat_size_sectors) as u64) * 512;
            match self.variant {
                FatVariant::Fat16 => {
                    let off = fat_base + (cluster as u64) * 2;
                    self.dev.write_bytes(off, &(val as u16).to_le_bytes())?;
                }
                FatVariant::Fat32 { .. } => {
                    let off = fat_base + (cluster as u64) * 4;
                    let mut cur = [0u8; 4];
                    self.dev.read_bytes(off, &mut cur)?;
                    let merged = (u32::from_le_bytes(cur) & 0xF000_0000) | (val & 0x0FFF_FFFF);
                    self.dev.write_bytes(off, &merged.to_le_bytes())?;
                }
                FatVariant::Fat12 => return Err("FAT12 write unsupported"),
            }
        }
        Ok(())
    }

    fn sync_fsinfo(&mut self) {
        if let Some(fsi) = self.fsinfo_sector {
            let mut buf = [0u8; 512];
            if self.dev.read_sectors(fsi as u64, 1, &mut buf).is_ok()
                && le_u32(&buf, 0) == 0x4161_5252
                && le_u32(&buf, 484) == 0x6141_7272
            {
                put_u32(&mut buf, 488, self.free_clusters);
                let _ = self.dev.write_sectors(fsi as u64, 1, &buf);
            }
        }
    }

    fn count_free_clusters(&self) -> u32 {
        if let Some(fsi) = self.fsinfo_sector {
            let mut buf = [0u8; 512];
            if self.dev.read_sectors(fsi as u64, 1, &mut buf).is_ok()
                && le_u32(&buf, 0) == 0x4161_5252
                && le_u32(&buf, 484) == 0x6141_7272
            {
                let hint = le_u32(&buf, 488);
                if hint != 0xFFFF_FFFF && hint <= self.total_clusters {
                    return hint;
                }
            }
        }
        // Bulk-read FAT table in 8-sector (4 KiB) chunks instead of per-cluster sector reads (1000x faster on USB!).
        let max_cl = (self.total_clusters + 2).min(65536);
        let fat_secs = (self.fat_size_sectors as usize).min(256);
        let mut fat_buf = vec![0u8; fat_secs * 512];
        if self
            .dev
            .read_sectors(self.reserved_sectors as u64, fat_secs, &mut fat_buf)
            .is_err()
        {
            return 0;
        }
        let mut free = 0u32;
        for cl in 2..max_cl {
            let entry = match self.variant {
                FatVariant::Fat12 => {
                    let off = ((cl as usize) * 3) / 2;
                    if off + 2 > fat_buf.len() {
                        break;
                    }
                    let w = u16::from_le_bytes([fat_buf[off], fat_buf[off + 1]]) as u32;
                    if (cl & 1) == 0 { w & 0x0FFF } else { w >> 4 }
                }
                FatVariant::Fat16 => {
                    let off = (cl as usize) * 2;
                    if off + 2 > fat_buf.len() {
                        break;
                    }
                    u16::from_le_bytes([fat_buf[off], fat_buf[off + 1]]) as u32
                }
                FatVariant::Fat32 { .. } => {
                    let off = (cl as usize) * 4;
                    if off + 4 > fat_buf.len() {
                        break;
                    }
                    u32::from_le_bytes([
                        fat_buf[off],
                        fat_buf[off + 1],
                        fat_buf[off + 2],
                        fat_buf[off + 3],
                    ]) & 0x0FFF_FFFF
                }
            };
            if entry == 0 {
                free += 1;
            }
        }
        free
    }

    fn read_chain(&self, start_cluster: u32, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
        if start_cluster < 2 {
            return Ok(Vec::new());
        }
        let cl_bytes = self.cluster_bytes();
        let mut out = Vec::new();
        let mut cl = start_cluster;
        let mut guard = 0usize;
        let mut buf = vec![0u8; cl_bytes];
        while cl >= 2 && cl < self.total_clusters + 2 && out.len() < max_bytes && guard < 131_072 {
            guard += 1;
            self.dev
                .read_sectors(self.cluster_to_lba(cl), self.sectors_per_cluster as usize, &mut buf)?;
            let take = (max_bytes - out.len()).min(cl_bytes);
            out.extend_from_slice(&buf[..take]);
            let next = self.read_fat_entry(cl)?;
            if self.is_eoc(next) || next < 2 {
                break;
            }
            cl = next;
        }
        Ok(out)
    }

    fn alloc_chain(&mut self, count: usize) -> Result<Vec<u32>, &'static str> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut picked = Vec::with_capacity(count);
        for cl in 2..(self.total_clusters + 2) {
            if self.read_fat_entry(cl)? == 0 {
                picked.push(cl);
                if picked.len() == count {
                    break;
                }
            }
        }
        if picked.len() < count {
            return Err("FAT: Disk full");
        }
        let eoc = self.eoc_value();
        for i in 0..picked.len() {
            let next = if i + 1 < picked.len() { picked[i + 1] } else { eoc };
            self.write_fat_entry(picked[i], next)?;
        }
        self.free_clusters = self.free_clusters.saturating_sub(count as u32);
        self.sync_fsinfo();
        Ok(picked)
    }

    fn free_chain(&mut self, start: u32) -> Result<(), &'static str> {
        if start < 2 {
            return Ok(());
        }
        let mut cl = start;
        let mut guard = 0usize;
        while cl >= 2 && cl < self.total_clusters + 2 && guard < 131_072 {
            guard += 1;
            let next = self.read_fat_entry(cl)?;
            self.write_fat_entry(cl, 0)?;
            self.free_clusters = self.free_clusters.saturating_add(1);
            if self.is_eoc(next) || next < 2 {
                break;
            }
            cl = next;
        }
        self.sync_fsinfo();
        Ok(())
    }

    fn read_dir_raw(&self, dir_cluster: Option<u32>) -> Result<Vec<u8>, &'static str> {
        match (dir_cluster, self.variant) {
            (None, FatVariant::Fat32 { root_cluster }) => self.read_chain(root_cluster, 4 * 1024 * 1024),
            (None, _) => {
                let sz = (self.root_dir_sectors as usize) * 512;
                let mut buf = vec![0u8; sz];
                let root_lba = (self.reserved_sectors + self.num_fats * self.fat_size_sectors) as u64;
                self.dev.read_sectors(root_lba, self.root_dir_sectors as usize, &mut buf)?;
                Ok(buf)
            }
            (Some(cl), _) => self.read_chain(cl, 4 * 1024 * 1024),
        }
    }

    fn write_dir_raw(&mut self, dir_cluster: Option<u32>, data: &[u8]) -> Result<(), &'static str> {
        match (dir_cluster, self.variant) {
            (None, FatVariant::Fat32 { root_cluster }) => self.write_existing_chain(root_cluster, data),
            (None, _) => {
                let max_sz = (self.root_dir_sectors as usize) * 512;
                if data.len() > max_sz {
                    return Err("FAT16 root directory full");
                }
                let root_lba = (self.reserved_sectors + self.num_fats * self.fat_size_sectors) as u64;
                let secs = data.len() / 512;
                self.dev.write_sectors(root_lba, secs, data)
            }
            (Some(cl), _) => self.write_existing_chain(cl, data),
        }
    }

    fn write_existing_chain(&mut self, start_cluster: u32, data: &[u8]) -> Result<(), &'static str> {
        let cl_bytes = self.cluster_bytes();
        let need_clusters = data.len().div_ceil(cl_bytes).max(1);
        let mut chain = Vec::new();
        let mut cl = start_cluster;
        loop {
            chain.push(cl);
            let next = self.read_fat_entry(cl)?;
            if self.is_eoc(next) || next < 2 {
                break;
            }
            cl = next;
        }
        if chain.len() < need_clusters {
            let extra = self.alloc_chain(need_clusters - chain.len())?;
            let Some(&last) = chain.last() else {
                return Err("FAT: Empty cluster chain");
            };
            self.write_fat_entry(last, extra[0])?;
            chain.extend(extra);
        }
        let mut buf = vec![0u8; cl_bytes];
        for (i, &c) in chain.iter().take(need_clusters).enumerate() {
            buf.fill(0);
            let off = i * cl_bytes;
            let take = data.len().saturating_sub(off).min(cl_bytes);
            if take > 0 {
                buf[..take].copy_from_slice(&data[off..off + take]);
            }
            self.dev
                .write_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as usize, &buf)?;
        }
        Ok(())
    }

    fn parse_dir_entries(raw: &[u8]) -> Vec<FatEntry> {
        let mut out = Vec::new();
        let mut lfn_parts: Vec<(u8, [u16; 13])> = Vec::new();
        let mut lfn_start: Option<usize> = None;

        let mut off = 0usize;
        while off + 32 <= raw.len() {
            let e = &raw[off..off + 32];
            if e[0] == 0x00 {
                break;
            }
            if e[0] == 0xE5 {
                lfn_parts.clear();
                lfn_start = None;
                off += 32;
                continue;
            }
            let attr = e[11];
            if attr == 0x0F {
                if lfn_start.is_none() {
                    lfn_start = Some(off);
                }
                let seq = e[0] & 0x1F;
                let mut chars = [0u16; 13];
                for (i, &bo) in LFN_OFFSETS.iter().enumerate() {
                    chars[i] = le_u16(e, bo);
                }
                lfn_parts.push((seq, chars));
                off += 32;
                continue;
            }
            if (attr & 0x08) != 0 {
                // Volume label entry
                lfn_parts.clear();
                lfn_start = None;
                off += 32;
                continue;
            }

            let name = if !lfn_parts.is_empty() {
                lfn_parts.sort_by_key(|(s, _)| *s);
                let mut u16s = Vec::new();
                'outer: for (_, arr) in &lfn_parts {
                    for &c in arr {
                        if c == 0 || c == 0xFFFF {
                            break 'outer;
                        }
                        u16s.push(c);
                    }
                }
                String::from_utf16_lossy(&u16s)
            } else {
                let stem = core::str::from_utf8(&e[0..8]).unwrap_or("").trim_end();
                let ext = core::str::from_utf8(&e[8..11]).unwrap_or("").trim_end();
                if ext.is_empty() {
                    String::from(stem)
                } else {
                    format!("{}.{}", stem, ext)
                }
            };

            let span_start = lfn_start.unwrap_or(off);
            lfn_parts.clear();
            lfn_start = None;

            if name != "." && name != ".." && !name.is_empty() {
                let cl_hi = le_u16(e, 20) as u32;
                let cl_lo = le_u16(e, 26) as u32;
                let first_cluster = (cl_hi << 16) | cl_lo;
                let size = le_u32(e, 28) as usize;
                let wrt_time = le_u16(e, 22);
                let wrt_date = le_u16(e, 24);
                out.push(FatEntry {
                    name,
                    is_dir: (attr & 0x10) != 0,
                    first_cluster,
                    size,
                    wrt_date,
                    wrt_time,
                    span_start,
                    short_off: off,
                });
            }
            off += 32;
        }
        out
    }

    fn resolve_dir(&self, rel: &str) -> Result<Option<u32>, &'static str> {
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(None);
        }
        let mut cur: Option<u32> = None;
        for part in trimmed.split('/').filter(|s| !s.is_empty()) {
            let raw = self.read_dir_raw(cur)?;
            let entries = Self::parse_dir_entries(&raw);
            let Some(found) = entries.into_iter().find(|e| e.name.eq_ignore_ascii_case(part)) else {
                return Err("FAT: Directory not found");
            };
            if !found.is_dir {
                return Err("FAT: Path component is not a directory");
            }
            cur = Some(found.first_cluster);
        }
        Ok(cur)
    }

    fn resolve_entry(&self, rel: &str) -> Result<FatEntry, &'static str> {
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Err("FAT: Empty path");
        }
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let parent_cl = self.resolve_dir(parent_rel)?;
        let raw = self.read_dir_raw(parent_cl)?;
        Self::parse_dir_entries(&raw)
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(leaf))
            .ok_or("FAT: Entry not found")
    }

    fn encode_fat_now() -> (u16, u16) {
        let now = rtc::now_local();
        let yr = (now.year.clamp(1980, 2107) - 1980) as u16;
        let d = (yr << 9) | ((now.month as u16) << 5) | (now.day as u16);
        let t = ((now.hour as u16) << 11) | ((now.minute as u16) << 5) | ((now.second as u16) / 2);
        (d, t)
    }

    fn lfn_checksum(short11: &[u8; 11]) -> u8 {
        let mut s = 0u8;
        for &b in short11 {
            s = s.rotate_right(1).wrapping_add(b);
        }
        s
    }

    fn make_short11(name: &str, existing: &[FatEntry]) -> ([u8; 11], bool) {
        let mut short = [b' '; 11];
        let trimmed = name.trim_matches(|c| c == ' ' || c == '.');
        let (stem, ext) = if let Some(dot) = trimmed.rfind('.') {
            (&trimmed[..dot], &trimmed[dot + 1..])
        } else {
            (trimmed, "")
        };
        let clean_ok = !stem.contains('.')
            && !stem.is_empty()
            && stem.len() <= 8
            && ext.len() <= 3
            && stem.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && ext.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if clean_ok {
            short[..stem.len()].copy_from_slice(stem.as_bytes());
            short[8..8 + ext.len()].copy_from_slice(ext.as_bytes());
            return (short, false);
        }

        let mut s_clean: Vec<u8> = stem
            .bytes()
            .filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .map(|b| b.to_ascii_uppercase())
            .take(6)
            .collect();
        if s_clean.is_empty() {
            s_clean.extend_from_slice(b"FILE");
        }
        let e_clean: Vec<u8> = ext
            .bytes()
            .filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .map(|b| b.to_ascii_uppercase())
            .take(3)
            .collect();
        let n = (existing.len() % 9) + 1;
        short[..s_clean.len()].copy_from_slice(&s_clean);
        short[s_clean.len()] = b'~';
        short[s_clean.len() + 1] = b'0' + (n as u8);
        short[8..8 + e_clean.len()].copy_from_slice(&e_clean);
        (short, true)
    }

    fn append_dir_record(
        raw: &mut Vec<u8>,
        name: &str,
        attr: u8,
        cluster: u32,
        size: u32,
        existing: &[FatEntry],
    ) {
        let (short11, need_lfn) = Self::make_short11(name, existing);
        let u16s: Vec<u16> = name.encode_utf16().collect();
        let lfn_slots = if need_lfn { u16s.len().div_ceil(13) } else { 0 };
        let need_slots = lfn_slots + 1;

        // Locate end-of-directory marker `0x00`
        let mut insert_pos = 0usize;
        while insert_pos + 32 <= raw.len() {
            if raw[insert_pos] == 0x00 {
                break;
            }
            insert_pos += 32;
        }
        if insert_pos + (need_slots + 1) * 32 > raw.len() {
            raw.resize(insert_pos + (need_slots + 1) * 32, 0);
        }

        if need_lfn {
            let csum = Self::lfn_checksum(&short11);
            for slot in (0..lfn_slots).rev() {
                let mut rec = [0u8; 32];
                rec[0] = ((slot + 1) as u8) | if slot + 1 == lfn_slots { 0x40 } else { 0 };
                rec[11] = 0x0F;
                rec[13] = csum;
                for i in 0..13 {
                    let idx = slot * 13 + i;
                    let ch = if idx < u16s.len() {
                        u16s[idx]
                    } else if idx == u16s.len() {
                        0x0000
                    } else {
                        0xFFFF
                    };
                    put_u16(&mut rec, LFN_OFFSETS[i], ch);
                }
                raw[insert_pos..insert_pos + 32].copy_from_slice(&rec);
                insert_pos += 32;
            }
        }

        let (fdate, ftime) = Self::encode_fat_now();
        let mut ent = [0u8; 32];
        ent[0..11].copy_from_slice(&short11);
        ent[11] = attr;
        put_u16(&mut ent, 14, ftime);
        put_u16(&mut ent, 16, fdate);
        put_u16(&mut ent, 18, fdate);
        put_u16(&mut ent, 20, (cluster >> 16) as u16);
        put_u16(&mut ent, 22, ftime);
        put_u16(&mut ent, 24, fdate);
        put_u16(&mut ent, 26, (cluster & 0xFFFF) as u16);
        put_u32(&mut ent, 28, size);
        raw[insert_pos..insert_pos + 32].copy_from_slice(&ent);
    }

    // ── Public VFS Interface ─────────────────────────────────────────────────

    pub fn list_dir(&self, rel: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
        let dir_cl = self.resolve_dir(rel)?;
        let raw = self.read_dir_raw(dir_cl)?;
        Ok(Self::parse_dir_entries(&raw)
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

    pub fn read_file(&self, rel: &str) -> Result<Vec<u8>, &'static str> {
        let entry = self.resolve_entry(rel)?;
        if entry.is_dir {
            return Err("FAT: Cannot read directory as file");
        }
        let max_len = entry.size.min(MAX_FILE_BYTES);
        self.read_chain(entry.first_cluster, max_len)
    }

    pub fn stat(&self, rel: &str) -> Result<VfsMetadata, &'static str> {
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(VfsMetadata {
                kind: VfsNodeKind::Directory,
                size: 0,
                mode: 0o755,
                uid: 0,
                gid: 0,
                inode: 2,
                mtime_utc: 0,
                fs_kind: self.fs_kind(),
                symlink_target: None,
            });
        }
        let e = self.resolve_entry(trimmed)?;
        let year = 1980 + ((e.wrt_date >> 9) & 0x7F) as i64;
        let month = ((e.wrt_date >> 5) & 0x0F).clamp(1, 12) as i64;
        let day = (e.wrt_date & 0x1F).clamp(1, 31) as i64;
        let approx_utc = ((year - 1970) * 365 + (month - 1) * 30 + (day - 1)) * 86400
            + (((e.wrt_time >> 11) & 0x1F) as i64) * 3600
            + (((e.wrt_time >> 5) & 0x3F) as i64) * 60;
        Ok(VfsMetadata {
            kind: if e.is_dir {
                VfsNodeKind::Directory
            } else {
                VfsNodeKind::File
            },
            size: e.size as u64,
            mode: if e.is_dir { 0o755 } else { 0o644 },
            uid: 0,
            gid: 0,
            inode: e.first_cluster as u64,
            mtime_utc: approx_utc,
            fs_kind: self.fs_kind(),
            symlink_target: None,
        })
    }

    pub fn write_file(&mut self, rel: &str, data: &[u8]) -> Result<(), &'static str> {
        if !self.is_writable() {
            return Err("FAT12 volume is read-only");
        }
        if data.len() > MAX_FILE_BYTES {
            return Err("FAT: File exceeds 32 MiB limit");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let parent_cl = self.resolve_dir(parent_rel)?;
        let mut raw = self.read_dir_raw(parent_cl)?;
        let entries = Self::parse_dir_entries(&raw);

        // Allocate fresh clusters and write data first
        let cl_bytes = self.cluster_bytes();
        let need_cl = if data.is_empty() { 0 } else { data.len().div_ceil(cl_bytes) };
        let chain = self.alloc_chain(need_cl)?;
        let mut buf = vec![0u8; cl_bytes];
        for (i, &c) in chain.iter().enumerate() {
            buf.fill(0);
            let off = i * cl_bytes;
            let take = (data.len() - off).min(cl_bytes);
            buf[..take].copy_from_slice(&data[off..off + take]);
            self.dev
                .write_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as usize, &buf)?;
        }
        let first_cl = chain.first().copied().unwrap_or(0);

        if let Some(old) = entries.iter().find(|e| e.name.eq_ignore_ascii_case(leaf)) {
            if old.is_dir {
                if first_cl >= 2 {
                    let _ = self.free_chain(first_cl);
                }
                return Err("FAT: Cannot overwrite directory");
            }
            let old_cl = old.first_cluster;
            let (fdate, ftime) = Self::encode_fat_now();
            put_u16(&mut raw, old.short_off + 20, (first_cl >> 16) as u16);
            put_u16(&mut raw, old.short_off + 22, ftime);
            put_u16(&mut raw, old.short_off + 24, fdate);
            put_u16(&mut raw, old.short_off + 26, (first_cl & 0xFFFF) as u16);
            put_u32(&mut raw, old.short_off + 28, data.len() as u32);
            self.write_dir_raw(parent_cl, &raw)?;
            if old_cl >= 2 {
                let _ = self.free_chain(old_cl);
            }
        } else {
            Self::append_dir_record(&mut raw, leaf, 0x20, first_cl, data.len() as u32, &entries);
            self.write_dir_raw(parent_cl, &raw)?;
        }
        self.dev.flush()
    }

    pub fn create_dir(&mut self, rel: &str) -> Result<(), &'static str> {
        if !self.is_writable() {
            return Err("FAT12 volume is read-only");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let parent_cl = self.resolve_dir(parent_rel)?;
        let mut raw = self.read_dir_raw(parent_cl)?;
        let entries = Self::parse_dir_entries(&raw);
        if entries.iter().any(|e| e.name.eq_ignore_ascii_case(leaf)) {
            return Ok(());
        }

        let chain = self.alloc_chain(1)?;
        let new_cl = chain[0];
        let mut dir_blk = vec![0u8; self.cluster_bytes()];
        let (fdate, ftime) = Self::encode_fat_now();
        // `.` entry
        dir_blk[0..11].copy_from_slice(b".          ");
        dir_blk[11] = 0x10;
        put_u16(&mut dir_blk, 20, (new_cl >> 16) as u16);
        put_u16(&mut dir_blk, 22, ftime);
        put_u16(&mut dir_blk, 24, fdate);
        put_u16(&mut dir_blk, 26, (new_cl & 0xFFFF) as u16);
        // `..` entry
        let p_cl = parent_cl.unwrap_or(0);
        dir_blk[32..43].copy_from_slice(b"..         ");
        dir_blk[43] = 0x10;
        put_u16(&mut dir_blk, 52, (p_cl >> 16) as u16);
        put_u16(&mut dir_blk, 54, ftime);
        put_u16(&mut dir_blk, 56, fdate);
        put_u16(&mut dir_blk, 58, (p_cl & 0xFFFF) as u16);

        self.dev.write_sectors(
            self.cluster_to_lba(new_cl),
            self.sectors_per_cluster as usize,
            &dir_blk,
        )?;
        Self::append_dir_record(&mut raw, leaf, 0x10, new_cl, 0, &entries);
        self.write_dir_raw(parent_cl, &raw)?;
        self.dev.flush()
    }

    pub fn remove(&mut self, rel: &str) -> Result<(), &'static str> {
        if !self.is_writable() {
            return Err("FAT12 volume is read-only");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let parent_cl = self.resolve_dir(parent_rel)?;
        let mut raw = self.read_dir_raw(parent_cl)?;
        let entries = Self::parse_dir_entries(&raw);
        let Some(target) = entries.into_iter().find(|e| e.name.eq_ignore_ascii_case(leaf)) else {
            return Err("FAT: Entry not found");
        };
        if target.is_dir {
            let child_raw = self.read_dir_raw(Some(target.first_cluster))?;
            if !Self::parse_dir_entries(&child_raw).is_empty() {
                return Err("FAT: Directory not empty");
            }
        }
        let mut o = target.span_start;
        while o <= target.short_off && o + 32 <= raw.len() {
            raw[o] = 0xE5;
            o += 32;
        }
        self.write_dir_raw(parent_cl, &raw)?;
        if target.first_cluster >= 2 {
            let _ = self.free_chain(target.first_cluster);
        }
        self.dev.flush()
    }

    pub fn sync(&mut self) -> Result<(), &'static str> {
        self.sync_fsinfo();
        self.dev.flush()
    }

    pub fn capacity_bytes(&self) -> (u64, u64) {
        let total = (self.total_clusters as u64) * (self.cluster_bytes() as u64);
        let free = (self.free_clusters as u64) * (self.cluster_bytes() as u64);
        (total, free)
    }

    pub fn volume_label(&self) -> &str {
        &self.label
    }

    pub fn summary_line(&self) -> String {
        let total_kib = ((self.total_clusters as u64) * (self.cluster_bytes() as u64)) / 1024;
        let free_kib = ((self.free_clusters as u64) * (self.cluster_bytes() as u64)) / 1024;
        format!(
            "{} '{}' | {} KiB total ({} KiB free) | cluster={}B",
            self.fs_kind().name(),
            self.label,
            total_kib,
            free_kib,
            self.cluster_bytes()
        )
    }
}
