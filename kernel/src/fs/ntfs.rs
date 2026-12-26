//! # Native NTFS 3.x Filesystem Driver (`kernel/src/fs/ntfs.rs`)
//!
//! Phase 20A pure `#![no_std]` Microsoft NTFS 3.x driver supporting:
//! - NTFS Boot Sector BPB parsing (`"NTFS    "`), variable cluster & MFT record sizes,
//! - Update Sequence Array (`USA`) sector fixup verification on `FILE` & `INDX` records,
//! - Fragmented `$MFT` lookup via MFT Record `0` non-resident data runs,
//! - `$VOLUME_NAME (0x60)` UTF-16LE label extraction from `$Volume` (MFT Record `3`),
//! - `$STANDARD_INFORMATION (0x10)` Windows FILETIME -> Unix UTC timestamp conversion,
//! - `$FILE_NAME (0x30)` UTF-16LE decoding with Win32/POSIX namespace preference,
//! - `$INDEX_ROOT (0x90)` & multi-block B-tree `$INDEX_ALLOCATION (0xA0)` directory traversal,
//! - Resident & Non-Resident multi-run `$DATA (0x80)` file reading (including sparse runs).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::fs::block::BlockDevice;
use crate::fs::{FsKind, VfsDirEntry, VfsMetadata, VfsNodeKind};

const MAX_NTFS_FILE_BYTES: usize = 32 * 1024 * 1024;
const NTFS_ROOT_MFT_RECORD: u64 = 5;
const NTFS_VOLUME_MFT_RECORD: u64 = 3;

const ATTR_STANDARD_INFO: u32 = 0x10;
const ATTR_VOLUME_NAME: u32 = 0x60;
const ATTR_DATA: u32 = 0x80;
const ATTR_INDEX_ROOT: u32 = 0x90;
const ATTR_INDEX_ALLOCATION: u32 = 0xA0;
const ATTR_END: u32 = 0xFFFF_FFFF;

const FILE_ATTR_DIRECTORY: u64 = 0x1000_0000;
const FILETIME_EPOCH_DIFF_SECS: i64 = 11_644_473_600;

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
        b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7],
    ])
}

#[derive(Debug, Clone, Copy)]
struct DataRun {
    /// Logical Cluster Number (`None` indicates a zero-filled sparse run).
    lcn: Option<u64>,
    cluster_count: u64,
}

#[derive(Debug, Clone)]
struct IndexItem {
    mft_record: u64,
    name: String,
    namespace: u8,
    is_dir: bool,
    size: u64,
}

/// Active mounted NTFS 3.x volume (safe read-only).
pub struct NtfsVolume {
    pub dev: BlockDevice,
    pub label: String,
    pub bytes_per_sector: u32,
    pub cluster_size: usize,
    pub mft_record_size: usize,
    pub index_block_size: usize,
    pub total_sectors: u64,
    pub mft_lcn: u64,
    mft_runs: Vec<DataRun>,
}

impl NtfsVolume {
    pub fn mount(dev: BlockDevice) -> Result<Self, &'static str> {
        let mut bpb = [0u8; 512];
        dev.read_sectors(0, 1, &mut bpb)?;
        if &bpb[3..11] != b"NTFS    " || bpb[510] != 0x55 || bpb[511] != 0xAA {
            return Err("NTFS: Invalid boot sector signature");
        }
        let bps = le_u16(&bpb, 11) as u32;
        let spc = bpb[13] as u32;
        if bps < 512 || !bps.is_power_of_two() || spc == 0 {
            return Err("NTFS: Invalid BPB sector/cluster geometry");
        }
        let cluster_size = (bps as usize).saturating_mul(spc as usize);
        let total_sectors = le_u64(&bpb, 40);
        let mft_lcn = le_u64(&bpb, 48);

        let raw_mft_sz = bpb[64] as i8;
        let mft_record_size = if raw_mft_sz < 0 {
            1usize << ((-raw_mft_sz) as u32).min(16)
        } else {
            (raw_mft_sz as usize).max(1) * cluster_size
        };

        let raw_idx_sz = bpb[68] as i8;
        let index_block_size = if raw_idx_sz < 0 {
            1usize << ((-raw_idx_sz) as u32).min(16)
        } else {
            (raw_idx_sz as usize).max(1) * cluster_size
        };

        let mut vol = Self {
            dev,
            label: String::from("NTFS_VOL"),
            bytes_per_sector: bps,
            cluster_size,
            mft_record_size,
            index_block_size,
            total_sectors,
            mft_lcn,
            mft_runs: Vec::new(),
        };

        // Read MFT Record 0 (`$MFT`) to obtain full non-resident `$MFT` data runs.
        let mut rec0 = vec![0u8; mft_record_size];
        vol.dev
            .read_bytes(mft_lcn.saturating_mul(cluster_size as u64), &mut rec0)?;
        if &rec0[0..4] != b"FILE" {
            return Err("NTFS: MFT Record 0 missing 'FILE' magic");
        }
        Self::apply_usa_fixup(&mut rec0, bps as usize)?;
        if let Some((_, runs, _)) = Self::find_nonresident_attr(&rec0, ATTR_DATA, None) {
            vol.mft_runs = runs;
        }

        // Extract volume label from MFT Record 3 (`$Volume`) if present.
        if let Ok(rec3) = vol.read_mft_record(NTFS_VOLUME_MFT_RECORD) {
            if let Some(vname_raw) = Self::find_resident_attr(&rec3, ATTR_VOLUME_NAME, None) {
                let decoded = decode_utf16le(vname_raw);
                if !decoded.trim().is_empty() {
                    vol.label = String::from(decoded.trim());
                }
            }
        }

        // Verify root directory (MFT Record 5) is readable.
        let _ = vol.read_mft_record(NTFS_ROOT_MFT_RECORD)?;
        Ok(vol)
    }

    fn apply_usa_fixup(buf: &mut [u8], sector_bytes: usize) -> Result<(), &'static str> {
        if buf.len() < 48 || sector_bytes < 512 {
            return Err("NTFS: Record buffer too small");
        }
        let usa_off = le_u16(buf, 4) as usize;
        let usa_cnt = le_u16(buf, 6) as usize;
        if usa_cnt < 2 || usa_off + usa_cnt * 2 > buf.len() {
            return Ok(());
        }
        let usn = le_u16(buf, usa_off);
        for s in 1..usa_cnt {
            let tail_off = s * sector_bytes - 2;
            if tail_off + 2 > buf.len() {
                break;
            }
            if le_u16(buf, tail_off) != usn {
                return Err("NTFS: Update Sequence Array (USA) torn-sector mismatch");
            }
            let orig_lo = buf[usa_off + s * 2];
            let orig_hi = buf[usa_off + s * 2 + 1];
            buf[tail_off] = orig_lo;
            buf[tail_off + 1] = orig_hi;
        }
        Ok(())
    }

    fn read_mft_record(&self, record_no: u64) -> Result<Vec<u8>, &'static str> {
        let byte_off = record_no
            .checked_mul(self.mft_record_size as u64)
            .ok_or("NTFS: MFT record offset overflow")?;
        let mut rec = vec![0u8; self.mft_record_size];

        if self.mft_runs.is_empty() {
            let abs = self
                .mft_lcn
                .saturating_mul(self.cluster_size as u64)
                .saturating_add(byte_off);
            self.dev.read_bytes(abs, &mut rec)?;
        } else {
            self.read_from_runs(&self.mft_runs, byte_off, &mut rec)?;
        }

        if &rec[0..4] != b"FILE" {
            return Err("NTFS: Corrupt MFT record magic");
        }
        Self::apply_usa_fixup(&mut rec, self.bytes_per_sector as usize)?;
        Ok(rec)
    }

    fn decode_data_runs(raw: &[u8]) -> Vec<DataRun> {
        let mut runs = Vec::new();
        let mut pos = 0usize;
        let mut cur_lcn: i64 = 0;

        while pos < raw.len() {
            let header = raw[pos];
            if header == 0 {
                break;
            }
            pos += 1;
            let len_sz = (header & 0x0F) as usize;
            let off_sz = ((header >> 4) & 0x0F) as usize;
            if len_sz == 0 || len_sz > 8 || off_sz > 8 || pos + len_sz + off_sz > raw.len() {
                break;
            }

            let mut count = 0u64;
            for i in 0..len_sz {
                count |= (raw[pos + i] as u64) << (i * 8);
            }
            pos += len_sz;

            let lcn = if off_sz == 0 {
                None
            } else {
                let mut delta = 0i64;
                for i in 0..off_sz {
                    delta |= (raw[pos + i] as i64) << (i * 8);
                }
                // Sign-extend `off_sz`-byte two's complement delta
                if (raw[pos + off_sz - 1] & 0x80) != 0 && off_sz < 8 {
                    delta |= !0i64 << (off_sz * 8);
                }
                cur_lcn = cur_lcn.wrapping_add(delta);
                if cur_lcn < 0 {
                    break;
                }
                Some(cur_lcn as u64)
            };
            pos += off_sz;

            if count > 0 {
                runs.push(DataRun {
                    lcn,
                    cluster_count: count,
                });
            }
        }
        runs
    }

    fn read_from_runs(&self, runs: &[DataRun], start_off: u64, out: &mut [u8]) -> Result<(), &'static str> {
        let mut v_off = 0u64;
        let target_end = start_off.saturating_add(out.len() as u64);
        out.fill(0);

        for run in runs {
            let run_bytes = run.cluster_count.saturating_mul(self.cluster_size as u64);
            let run_end = v_off.saturating_add(run_bytes);
            if run_end <= start_off {
                v_off = run_end;
                continue;
            }
            if v_off >= target_end {
                break;
            }
            let overlap_start = start_off.max(v_off);
            let overlap_end = target_end.min(run_end);
            let len = (overlap_end - overlap_start) as usize;
            let dst_idx = (overlap_start - start_off) as usize;
            if let Some(lcn) = run.lcn {
                let disk_off = lcn
                    .saturating_mul(self.cluster_size as u64)
                    .saturating_add(overlap_start - v_off);
                self.dev.read_bytes(disk_off, &mut out[dst_idx..dst_idx + len])?;
            }
            v_off = run_end;
        }
        Ok(())
    }

    fn attr_name_matches(attr: &[u8], want_name: Option<&str>) -> bool {
        let name_len = attr[9] as usize;
        let name_off = le_u16(attr, 10) as usize;
        match want_name {
            None => name_len == 0,
            Some(w) => {
                if name_len == 0 || name_off + name_len * 2 > attr.len() {
                    return false;
                }
                let decoded = decode_utf16le(&attr[name_off..name_off + name_len * 2]);
                decoded == w
            }
        }
    }

    fn find_resident_attr<'a>(
        rec: &'a [u8],
        want_type: u32,
        want_name: Option<&str>,
    ) -> Option<&'a [u8]> {
        let mut off = le_u16(rec, 20) as usize;
        while off + 16 <= rec.len() {
            let atype = le_u32(rec, off);
            if atype == ATTR_END {
                break;
            }
            let alen = le_u32(rec, off + 4) as usize;
            if alen < 16 || off + alen > rec.len() {
                break;
            }
            let attr = &rec[off..off + alen];
            let non_res = attr[8];
            if atype == want_type && non_res == 0 && Self::attr_name_matches(attr, want_name) {
                let val_len = le_u32(attr, 16) as usize;
                let val_off = le_u16(attr, 20) as usize;
                if val_off + val_len <= attr.len() {
                    return Some(&attr[val_off..val_off + val_len]);
                }
            }
            off += alen;
        }
        None
    }

    fn find_nonresident_attr(
        rec: &[u8],
        want_type: u32,
        want_name: Option<&str>,
    ) -> Option<(u64, Vec<DataRun>, u64)> {
        let mut off = le_u16(rec, 20) as usize;
        while off + 64 <= rec.len() {
            let atype = le_u32(rec, off);
            if atype == ATTR_END {
                break;
            }
            let alen = le_u32(rec, off + 4) as usize;
            if alen < 64 || off + alen > rec.len() {
                break;
            }
            let attr = &rec[off..off + alen];
            let non_res = attr[8];
            if atype == want_type && non_res != 0 && Self::attr_name_matches(attr, want_name) {
                let run_off = le_u16(attr, 32) as usize;
                let alloc_sz = le_u64(attr, 40);
                let real_sz = le_u64(attr, 48);
                if run_off < attr.len() {
                    let runs = Self::decode_data_runs(&attr[run_off..]);
                    return Some((real_sz, runs, alloc_sz));
                }
            }
            off += alen;
        }
        None
    }

    fn parse_index_entries(stream: &[u8], out: &mut Vec<IndexItem>) {
        let mut pos = 0usize;
        while pos + 16 <= stream.len() {
            let mft_ref = le_u64(stream, pos) & 0x0000_FFFF_FFFF_FFFF;
            let entry_len = le_u16(stream, pos + 8) as usize;
            let key_len = le_u16(stream, pos + 10) as usize;
            let flags = le_u32(stream, pos + 12);

            if entry_len < 16 || pos + entry_len > stream.len() {
                break;
            }
            if (flags & 0x02) != 0 {
                // Last entry sentinel in this index node
                break;
            }
            if key_len >= 66 && pos + 16 + key_len <= stream.len() {
                let fn_attr = &stream[pos + 16..pos + 16 + key_len];
                let real_size = le_u64(fn_attr, 48);
                let fn_flags = le_u64(fn_attr, 56);
                let name_len = fn_attr[64] as usize;
                let namespace = fn_attr[65];
                if 66 + name_len * 2 <= fn_attr.len() {
                    let name = decode_utf16le(&fn_attr[66..66 + name_len * 2]);
                    if !name.is_empty() && name != "." && name != ".." {
                        out.push(IndexItem {
                            mft_record: mft_ref,
                            name,
                            namespace,
                            is_dir: (fn_flags & FILE_ATTR_DIRECTORY) != 0,
                            size: real_size,
                        });
                    }
                }
            }
            pos += entry_len;
        }
    }

    fn list_dir_mft(&self, mft_rec_no: u64) -> Result<Vec<IndexItem>, &'static str> {
        let rec = self.read_mft_record(mft_rec_no)?;
        let flags = le_u16(&rec, 22);
        if (flags & 0x02) == 0 {
            return Err("NTFS: MFT record is not a directory");
        }

        let mut raw_items: Vec<IndexItem> = Vec::new();

        // 1. Parse resident `$INDEX_ROOT` (`$I30`)
        if let Some(ir) = Self::find_resident_attr(&rec, ATTR_INDEX_ROOT, Some("$I30")) {
            if ir.len() >= 32 {
                // Index Root Header = 16 bytes, followed by Index Node Header (offset 16)
                let entries_off = 16 + le_u32(ir, 16) as usize;
                let total_sz = (16 + le_u32(ir, 20) as usize).min(ir.len());
                if entries_off < total_sz {
                    Self::parse_index_entries(&ir[entries_off..total_sz], &mut raw_items);
                }
            }
        }

        // 2. Parse non-resident `$INDEX_ALLOCATION` (`$I30`) blocks for larger directories
        if let Some((real_sz, runs, alloc_sz)) =
            Self::find_nonresident_attr(&rec, ATTR_INDEX_ALLOCATION, Some("$I30"))
        {
            let byte_sz = (real_sz.max(alloc_sz) as usize).min(4 * 1024 * 1024);
            let mut ia_buf = vec![0u8; byte_sz];
            self.read_from_runs(&runs, 0, &mut ia_buf)?;
            let blk_sz = self.index_block_size.max(512);
            let mut off = 0usize;
            while off + blk_sz <= ia_buf.len() {
                let blk = &mut ia_buf[off..off + blk_sz];
                if &blk[0..4] == b"INDX" && Self::apply_usa_fixup(blk, self.bytes_per_sector as usize).is_ok()
                {
                    // Index Allocation block header = 24 bytes, Index Node Header at byte 24
                    let entries_off = 24 + le_u32(blk, 24) as usize;
                    let used_end = (24 + le_u32(blk, 28) as usize).min(blk.len());
                    if entries_off < used_end {
                        Self::parse_index_entries(&blk[entries_off..used_end], &mut raw_items);
                    }
                }
                off += blk_sz;
            }
        }

        // Deduplicate multiple `$FILE_NAME` entries pointing to the same MFT record
        // (preferring Win32/POSIX/Win32+DOS over legacy 8.3 DOS namespace `2`) and hide NTFS metafiles `< 16`.
        let mut dedup: Vec<IndexItem> = Vec::new();
        for item in raw_items {
            if mft_rec_no == NTFS_ROOT_MFT_RECORD && (item.mft_record < 16 || item.name.starts_with('$')) {
                continue;
            }
            if let Some(ex) = dedup.iter_mut().find(|d| d.mft_record == item.mft_record) {
                if ex.namespace == 2 && item.namespace != 2 {
                    *ex = item;
                }
            } else {
                dedup.push(item);
            }
        }
        Ok(dedup)
    }

    fn resolve_mft_record(&self, rel: &str) -> Result<u64, &'static str> {
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(NTFS_ROOT_MFT_RECORD);
        }
        let mut cur = NTFS_ROOT_MFT_RECORD;
        for part in trimmed.split('/').filter(|s| !s.is_empty()) {
            let items = self.list_dir_mft(cur)?;
            let Some(hit) = items.into_iter().find(|i| i.name.eq_ignore_ascii_case(part)) else {
                return Err("NTFS: Path not found");
            };
            cur = hit.mft_record;
        }
        Ok(cur)
    }

    fn read_file_mft(&self, mft_rec_no: u64) -> Result<Vec<u8>, &'static str> {
        let rec = self.read_mft_record(mft_rec_no)?;
        let flags = le_u16(&rec, 22);
        if (flags & 0x02) != 0 {
            return Err("NTFS: Cannot read directory as file");
        }
        if let Some(res) = Self::find_resident_attr(&rec, ATTR_DATA, None) {
            return Ok(res.to_vec());
        }
        if let Some((real_sz, runs, _)) = Self::find_nonresident_attr(&rec, ATTR_DATA, None) {
            let sz = (real_sz as usize).min(MAX_NTFS_FILE_BYTES);
            let mut out = vec![0u8; sz];
            self.read_from_runs(&runs, 0, &mut out)?;
            return Ok(out);
        }
        Ok(Vec::new())
    }

    // ── Public VFS Interface ─────────────────────────────────────────────────

    pub fn list_dir(&self, rel: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
        let mft_no = self.resolve_mft_record(rel)?;
        let items = self.list_dir_mft(mft_no)?;
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            let mut sz = it.size as usize;
            if !it.is_dir && sz == 0 {
                // Refresh real `$DATA` size when index entry cached size is 0
                if let Ok(r) = self.read_mft_record(it.mft_record) {
                    if let Some(res) = Self::find_resident_attr(&r, ATTR_DATA, None) {
                        sz = res.len();
                    } else if let Some((rsz, _, _)) = Self::find_nonresident_attr(&r, ATTR_DATA, None) {
                        sz = rsz as usize;
                    }
                }
            }
            out.push(VfsDirEntry {
                name: it.name,
                kind: if it.is_dir {
                    VfsNodeKind::Directory
                } else {
                    VfsNodeKind::File
                },
                size: sz,
            });
        }
        Ok(out)
    }

    pub fn read_file(&self, rel: &str) -> Result<Vec<u8>, &'static str> {
        let mft_no = self.resolve_mft_record(rel)?;
        self.read_file_mft(mft_no)
    }

    pub fn stat(&self, rel: &str) -> Result<VfsMetadata, &'static str> {
        let mft_no = self.resolve_mft_record(rel)?;
        let rec = self.read_mft_record(mft_no)?;
        let is_dir = (le_u16(&rec, 22) & 0x02) != 0;

        let mut mtime_utc = 0i64;
        if let Some(si) = Self::find_resident_attr(&rec, ATTR_STANDARD_INFO, None) {
            if si.len() >= 16 {
                let ft = le_u64(si, 8);
                let secs = (ft / 10_000_000) as i64;
                mtime_utc = secs.saturating_sub(FILETIME_EPOCH_DIFF_SECS);
            }
        }

        let size = if is_dir {
            0
        } else if let Some(res) = Self::find_resident_attr(&rec, ATTR_DATA, None) {
            res.len() as u64
        } else if let Some((rsz, _, _)) = Self::find_nonresident_attr(&rec, ATTR_DATA, None) {
            rsz
        } else {
            0
        };

        Ok(VfsMetadata {
            kind: if is_dir {
                VfsNodeKind::Directory
            } else {
                VfsNodeKind::File
            },
            size,
            mode: if is_dir { 0o555 } else { 0o444 },
            uid: 0,
            gid: 0,
            inode: mft_no,
            mtime_utc,
            fs_kind: FsKind::Ntfs,
            symlink_target: None,
        })
    }

    pub fn capacity_bytes(&self) -> (u64, u64) {
        let total = self.total_sectors * (self.bytes_per_sector as u64);
        (total, 0)
    }

    pub fn volume_label(&self) -> &str {
        &self.label
    }

    pub fn summary_line(&self) -> String {
        let total_kib = (self.total_sectors * (self.bytes_per_sector as u64)) / 1024;
        format!(
            "NTFS 3.x '{}' | {} KiB | cluster={}B | MFT={}B (R/O)",
            self.label, total_kib, self.cluster_size, self.mft_record_size
        )
    }
}

fn decode_utf16le(raw: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(raw.len() / 2);
    let mut i = 0;
    while i + 1 < raw.len() {
        u16s.push(u16::from_le_bytes([raw[i], raw[i + 1]]));
        i += 2;
    }
    String::from_utf16_lossy(&u16s)
}
