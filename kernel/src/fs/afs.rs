//! # Artan File System (`AFS` — `kernel/src/fs/afs.rs`)
//!
//! Phase 20A native journaled filesystem designed specifically for **Artan OS**:
//! - **4 KiB blocks** with 64-bit block addressing & redundant primary + backup superblocks
//! - **Write-Ahead Log (WAL) Journal** (`AFSJRNL1`) with CRC32 payload & header checksums
//!   and automatic crash replay on mount
//! - **Extent-based allocation** (`8` direct extents + `255`-entry indirect extent block)
//!   plus **128-byte inline small-file & fast-symlink storage** inside each 256-byte inode
//! - **Per-inode IEEE CRC32 integrity**, native UTF-8 filenames (up to 255 bytes),
//!   POSIX permissions (`mode`, `uid`, `gid`), timestamps, symbolic links, `mkfs`, and `fsck`

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use artan_shared::artapp::crc32;

use crate::crypto::rng;
use crate::drivers::rtc;
use crate::fs::block::BlockDevice;
use crate::fs::{FsKind, VfsDirEntry, VfsMetadata, VfsNodeKind};
use crate::serial_println;

pub const AFS_BLOCK_SIZE: usize = 4096;
pub const AFS_MAGIC: &[u8; 8] = b"ARTANFS1";
pub const AFS_JOURNAL_MAGIC: &[u8; 8] = b"AFSJRNL1";
pub const AFS_VERSION: u32 = 1;

const AFS_INODE_SIZE: usize = 256;
const AFS_INODES_PER_BLOCK: usize = AFS_BLOCK_SIZE / AFS_INODE_SIZE; // 16
const AFS_MAX_JOURNAL_ENTRIES: usize = 15;
const AFS_DEFAULT_JOURNAL_BLOCKS: u32 = 16; // 1 header + 15 data slots
const AFS_INLINE_CAP: usize = 128;
const AFS_MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

const AFS_FLAG_CLEAN: u32 = 1 << 0;

const JOURNAL_STATE_EMPTY: u32 = 0;
const JOURNAL_STATE_WRITING: u32 = 1;
const JOURNAL_STATE_COMMITTED: u32 = 2;

const INODE_KIND_FREE: u16 = 0;
const INODE_KIND_FILE: u16 = 1;
const INODE_KIND_DIR: u16 = 2;
const INODE_KIND_SYMLINK: u16 = 3;

const INODE_FLAG_INLINE: u32 = 1 << 0;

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
#[inline]
fn le_i64(b: &[u8], o: usize) -> i64 {
    i64::from_le_bytes([
        b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7],
    ])
}
#[inline]
fn put_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
#[inline]
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
#[inline]
fn put_u64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
#[inline]
fn put_i64(b: &mut [u8], o: usize, v: i64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

#[derive(Debug, Clone, Copy, Default)]
struct AfsExtent {
    logical_block: u32,
    block_count: u32,
    phys_block: u64,
}

#[derive(Debug, Clone)]
pub struct AfsSuperblock {
    pub version: u32,
    pub block_size: u32,
    pub total_blocks: u64,
    pub journal_start: u64,
    pub journal_blocks: u32,
    pub bitmap_blocks: u32,
    pub bitmap_start: u64,
    pub inode_table_start: u64,
    pub inode_count: u32,
    pub root_inode: u32,
    pub data_start: u64,
    pub free_blocks: u64,
    pub free_inodes: u32,
    pub flags: u32,
    pub journal_seq: u64,
    pub uuid: [u8; 16],
    pub created_utc: i64,
    pub label: String,
    pub mounted_utc: i64,
}

impl AfsSuperblock {
    fn decode(blk: &[u8]) -> Result<Self, &'static str> {
        if blk.len() < 164 || &blk[0..8] != AFS_MAGIC {
            return Err("AFS: Invalid superblock magic");
        }
        let stored_crc = le_u32(blk, 160);
        if crc32(&blk[0..160]) != stored_crc {
            return Err("AFS: Superblock CRC32 mismatch");
        }
        let version = le_u32(blk, 8);
        let block_size = le_u32(blk, 12);
        if version != AFS_VERSION || block_size != AFS_BLOCK_SIZE as u32 {
            return Err("AFS: Unsupported version or block size");
        }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&blk[96..112]);
        let lbl_end = blk[120..152].iter().position(|&c| c == 0).unwrap_or(32);
        let label = String::from(core::str::from_utf8(&blk[120..120 + lbl_end]).unwrap_or("ARTAN_AFS"));

        Ok(Self {
            version,
            block_size,
            total_blocks: le_u64(blk, 16),
            journal_start: le_u64(blk, 24),
            journal_blocks: le_u32(blk, 32),
            bitmap_blocks: le_u32(blk, 36),
            bitmap_start: le_u64(blk, 40),
            inode_table_start: le_u64(blk, 48),
            inode_count: le_u32(blk, 56),
            root_inode: le_u32(blk, 60),
            data_start: le_u64(blk, 64),
            free_blocks: le_u64(blk, 72),
            free_inodes: le_u32(blk, 80),
            flags: le_u32(blk, 84),
            journal_seq: le_u64(blk, 88),
            uuid,
            created_utc: le_i64(blk, 112),
            label,
            mounted_utc: le_i64(blk, 152),
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut blk = vec![0u8; AFS_BLOCK_SIZE];
        blk[0..8].copy_from_slice(AFS_MAGIC);
        put_u32(&mut blk, 8, self.version);
        put_u32(&mut blk, 12, self.block_size);
        put_u64(&mut blk, 16, self.total_blocks);
        put_u64(&mut blk, 24, self.journal_start);
        put_u32(&mut blk, 32, self.journal_blocks);
        put_u32(&mut blk, 36, self.bitmap_blocks);
        put_u64(&mut blk, 40, self.bitmap_start);
        put_u64(&mut blk, 48, self.inode_table_start);
        put_u32(&mut blk, 56, self.inode_count);
        put_u32(&mut blk, 60, self.root_inode);
        put_u64(&mut blk, 64, self.data_start);
        put_u64(&mut blk, 72, self.free_blocks);
        put_u32(&mut blk, 80, self.free_inodes);
        put_u32(&mut blk, 84, self.flags);
        put_u64(&mut blk, 88, self.journal_seq);
        blk[96..112].copy_from_slice(&self.uuid);
        put_i64(&mut blk, 112, self.created_utc);
        let lbl = self.label.as_bytes();
        let n = lbl.len().min(31);
        blk[120..120 + n].copy_from_slice(&lbl[..n]);
        put_i64(&mut blk, 152, self.mounted_utc);
        let c = crc32(&blk[0..160]);
        put_u32(&mut blk, 160, c);
        blk
    }
}

#[derive(Debug, Clone)]
struct AfsInode {
    inode_no: u32,
    kind: u16,
    mode: u16,
    uid: u32,
    gid: u32,
    links_count: u32,
    flags: u32,
    size: u64,
    ctime_utc: i64,
    mtime_utc: i64,
    atime_utc: i64,
    indirect_extent_block: u64,
    inline_or_extents: [u8; 128],
}

impl AfsInode {
    fn empty(inode_no: u32) -> Self {
        Self {
            inode_no,
            kind: INODE_KIND_FREE,
            mode: 0,
            uid: 0,
            gid: 0,
            links_count: 0,
            flags: 0,
            size: 0,
            ctime_utc: 0,
            mtime_utc: 0,
            atime_utc: 0,
            indirect_extent_block: 0,
            inline_or_extents: [0u8; 128],
        }
    }

    fn decode(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < AFS_INODE_SIZE {
            return Err("AFS: Truncated inode");
        }
        let kind = le_u16(raw, 4);
        if kind != INODE_KIND_FREE {
            let stored = le_u32(raw, 252);
            if crc32(&raw[0..252]) != stored {
                return Err("AFS: Inode CRC32 corruption");
            }
        }
        let mut payload = [0u8; 128];
        payload.copy_from_slice(&raw[64..192]);
        Ok(Self {
            inode_no: le_u32(raw, 0),
            kind,
            mode: le_u16(raw, 6),
            uid: le_u32(raw, 8),
            gid: le_u32(raw, 12),
            links_count: le_u32(raw, 16),
            flags: le_u32(raw, 20),
            size: le_u64(raw, 24),
            ctime_utc: le_i64(raw, 32),
            mtime_utc: le_i64(raw, 40),
            atime_utc: le_i64(raw, 48),
            indirect_extent_block: le_u64(raw, 56),
            inline_or_extents: payload,
        })
    }

    fn encode(&self) -> [u8; AFS_INODE_SIZE] {
        let mut out = [0u8; AFS_INODE_SIZE];
        put_u32(&mut out, 0, self.inode_no);
        put_u16(&mut out, 4, self.kind);
        put_u16(&mut out, 6, self.mode);
        put_u32(&mut out, 8, self.uid);
        put_u32(&mut out, 12, self.gid);
        put_u32(&mut out, 16, self.links_count);
        put_u32(&mut out, 20, self.flags);
        put_u64(&mut out, 24, self.size);
        put_i64(&mut out, 32, self.ctime_utc);
        put_i64(&mut out, 40, self.mtime_utc);
        put_i64(&mut out, 48, self.atime_utc);
        put_u64(&mut out, 56, self.indirect_extent_block);
        out[64..192].copy_from_slice(&self.inline_or_extents);
        let c = crc32(&out[0..252]);
        put_u32(&mut out, 252, c);
        out
    }

    fn direct_extents(&self) -> Vec<AfsExtent> {
        if (self.flags & INODE_FLAG_INLINE) != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..8 {
            let o = i * 16;
            let count = le_u32(&self.inline_or_extents, o + 4);
            let phys = le_u64(&self.inline_or_extents, o + 8);
            if count > 0 && phys > 0 {
                out.push(AfsExtent {
                    logical_block: le_u32(&self.inline_or_extents, o),
                    block_count: count,
                    phys_block: phys,
                });
            }
        }
        out
    }

    fn set_direct_extents(&mut self, exts: &[AfsExtent]) {
        self.flags &= !INODE_FLAG_INLINE;
        self.inline_or_extents = [0u8; 128];
        for (i, e) in exts.iter().take(8).enumerate() {
            let o = i * 16;
            put_u32(&mut self.inline_or_extents, o, e.logical_block);
            put_u32(&mut self.inline_or_extents, o + 4, e.block_count);
            put_u64(&mut self.inline_or_extents, o + 8, e.phys_block);
        }
    }

    fn node_kind(&self) -> VfsNodeKind {
        match self.kind {
            INODE_KIND_DIR => VfsNodeKind::Directory,
            INODE_KIND_SYMLINK => VfsNodeKind::Symlink,
            _ => VfsNodeKind::File,
        }
    }
}

/// Integrity audit summary produced by [`AfsVolume::fsck`].
#[derive(Debug, Clone)]
pub struct AfsFsckReport {
    pub superblock_ok: bool,
    pub backup_superblock_ok: bool,
    pub journal_replayed: bool,
    pub inodes_checked: u32,
    pub corrupt_inodes: u32,
    pub used_blocks_verified: u64,
    pub free_blocks_reported: u64,
    pub free_blocks_actual: u64,
    pub ok: bool,
}

/// Active mounted Artan File System volume with WAL journaling & RAM metadata caches.
pub struct AfsVolume {
    pub dev: BlockDevice,
    pub sb: AfsSuperblock,
    pub journal_replayed_on_mount: bool,
    bitmap_cache: Vec<u8>,
    inode_block_cache: RefCell<Vec<Option<Vec<u8>>>>,
    next_free_inode_hint: u32,
    next_free_block_hint: u64,
}

impl AfsVolume {
    /// Formats `dev` with a clean `AFS` journaled filesystem and root directory `/`.
    pub fn format(mut dev: BlockDevice, label: &str) -> Result<Self, &'static str> {
        let total_blocks = dev.byte_len() / (AFS_BLOCK_SIZE as u64);
        if total_blocks < 32 {
            return Err("AFS: Volume too small (minimum 128 KiB / 32 blocks)");
        }

        let journal_start = 1u64;
        let journal_blocks = AFS_DEFAULT_JOURNAL_BLOCKS.min((total_blocks as u32) / 4).max(4);
        let bitmap_start = journal_start + journal_blocks as u64;
        let bits_per_blk = (AFS_BLOCK_SIZE * 8) as u64;
        let bitmap_blocks = total_blocks.div_ceil(bits_per_blk).max(1) as u32;
        let inode_table_start = bitmap_start + bitmap_blocks as u64;

        // Allocate ~1 inode per 4 blocks (clamped to 64..16384, aligned to 16 inodes/block).
        let desired_inodes = ((total_blocks / 4) as u32).clamp(64, 16384);
        let inode_blocks = desired_inodes.div_ceil(AFS_INODES_PER_BLOCK as u32);
        let inode_count = inode_blocks * (AFS_INODES_PER_BLOCK as u32);
        let data_start = inode_table_start + inode_blocks as u64;

        if data_start + 4 >= total_blocks {
            return Err("AFS: Insufficient space for data region");
        }

        // Reserve backup superblock in the last block (`total_blocks - 1`).
        let usable_data_end = total_blocks - 1;
        let root_dir_block = data_start;
        let free_blocks = usable_data_end.saturating_sub(data_start + 1);
        let free_inodes = inode_count.saturating_sub(2); // inode 0 reserved + inode 1 = root

        let mut uuid = [0u8; 16];
        rng::fill_bytes(&mut uuid);
        let now = rtc::now_utc_epoch_secs();
        let clean_label = if label.trim().is_empty() {
            String::from("ARTAN_AFS")
        } else {
            String::from(label.trim())
        };

        let sb = AfsSuperblock {
            version: AFS_VERSION,
            block_size: AFS_BLOCK_SIZE as u32,
            total_blocks,
            journal_start,
            journal_blocks,
            bitmap_blocks,
            bitmap_start,
            inode_table_start,
            inode_count,
            root_inode: 1,
            data_start,
            free_blocks,
            free_inodes,
            flags: AFS_FLAG_CLEAN,
            journal_seq: 1,
            uuid,
            created_utc: now,
            label: clean_label,
            mounted_utc: now,
        };

        let zero_blk = vec![0u8; AFS_BLOCK_SIZE];

        // 1. Write empty WAL journal header + clear metadata blocks.
        let mut jhdr = vec![0u8; AFS_BLOCK_SIZE];
        jhdr[0..8].copy_from_slice(AFS_JOURNAL_MAGIC);
        put_u64(&mut jhdr, 8, 1);
        put_u32(&mut jhdr, 16, JOURNAL_STATE_EMPTY);
        let hc = crc32(&jhdr[0..148]);
        put_u32(&mut jhdr, 148, hc);
        Self::write_block_raw(&mut dev, journal_start, &jhdr)?;
        for b in 1..journal_blocks as u64 {
            Self::write_block_raw(&mut dev, journal_start + b, &zero_blk)?;
        }

        // 2. Build block allocation bitmap (mark blocks `0..=root_dir_block` and backup sb used).
        let mut bm = vec![0u8; (bitmap_blocks as usize) * AFS_BLOCK_SIZE];
        for blk_idx in 0..=root_dir_block {
            Self::bitmap_set(&mut bm, blk_idx, true);
        }
        Self::bitmap_set(&mut bm, total_blocks - 1, true);
        for i in 0..bitmap_blocks as u64 {
            let off = (i as usize) * AFS_BLOCK_SIZE;
            Self::write_block_raw(&mut dev, bitmap_start + i, &bm[off..off + AFS_BLOCK_SIZE])?;
        }

        // 3. Clear inode table and write Root Inode #1 (`/`).
        let mut root_inode = AfsInode::empty(1);
        root_inode.kind = INODE_KIND_DIR;
        root_inode.mode = 0o755;
        root_inode.uid = 0;
        root_inode.gid = 0;
        root_inode.links_count = 2;
        root_inode.size = AFS_BLOCK_SIZE as u64;
        root_inode.ctime_utc = now;
        root_inode.mtime_utc = now;
        root_inode.atime_utc = now;
        root_inode.set_direct_extents(&[AfsExtent {
            logical_block: 0,
            block_count: 1,
            phys_block: root_dir_block,
        }]);

        let mut it0 = vec![0u8; AFS_BLOCK_SIZE];
        it0[AFS_INODE_SIZE..2 * AFS_INODE_SIZE].copy_from_slice(&root_inode.encode());
        Self::write_block_raw(&mut dev, inode_table_start, &it0)?;
        for i in 1..inode_blocks as u64 {
            Self::write_block_raw(&mut dev, inode_table_start + i, &zero_blk)?;
        }

        // 4. Initialize empty root directory block (single spanning free record).
        let mut root_blk = vec![0u8; AFS_BLOCK_SIZE];
        put_u32(&mut root_blk, 0, 0);
        put_u16(&mut root_blk, 4, AFS_BLOCK_SIZE as u16);
        Self::write_block_raw(&mut dev, root_dir_block, &root_blk)?;

        // 5. Write primary superblock (Block 0) and backup superblock (last block).
        let sb_bytes = sb.encode();
        Self::write_block_raw(&mut dev, 0, &sb_bytes)?;
        Self::write_block_raw(&mut dev, total_blocks - 1, &sb_bytes)?;
        dev.flush()?;

        let mut it_cache = vec![None; inode_blocks as usize];
        it_cache[0] = Some(it0);

        Ok(Self {
            dev,
            sb,
            journal_replayed_on_mount: false,
            bitmap_cache: bm,
            inode_block_cache: RefCell::new(it_cache),
            next_free_inode_hint: 2,
            next_free_block_hint: root_dir_block + 1,
        })
    }

    /// Mounts an existing `AFS` volume, falling back to the backup superblock if needed
    /// and automatically replaying any committed WAL journal transaction after an unclean shutdown.
    pub fn mount(mut dev: BlockDevice) -> Result<Self, &'static str> {
        let mut blk0 = vec![0u8; AFS_BLOCK_SIZE];
        Self::read_block_raw(&dev, 0, &mut blk0)?;

        let mut sb = match AfsSuperblock::decode(&blk0) {
            Ok(s) => s,
            Err(_) => {
                // Attempt automatic recovery from backup superblock in last block!
                let total_blocks = dev.byte_len() / (AFS_BLOCK_SIZE as u64);
                if total_blocks < 32 {
                    return Err("AFS: Superblock corrupt and volume too small");
                }
                let mut bkp = vec![0u8; AFS_BLOCK_SIZE];
                Self::read_block_raw(&dev, total_blocks - 1, &mut bkp)?;
                let recovered = AfsSuperblock::decode(&bkp)?;
                let _ = Self::write_block_raw(&mut dev, 0, &recovered.encode());
                serial_println!("[AFS] Recovered primary superblock from backup block {}", total_blocks - 1);
                recovered
            }
        };

        let replayed = Self::replay_journal_if_needed(&mut dev, &sb)?;
        if replayed {
            // Re-read superblock in case WAL transaction updated block 0!
            Self::read_block_raw(&dev, 0, &mut blk0)?;
            if let Ok(updated) = AfsSuperblock::decode(&blk0) {
                sb = updated;
            }
            serial_println!(
                "[AFS] WAL journal replayed cleanly on '{}' (seq={}).",
                sb.label,
                sb.journal_seq
            );
        }

        sb.mounted_utc = rtc::now_utc_epoch_secs();
        let mut bitmap_cache = vec![0u8; (sb.bitmap_blocks as usize) * AFS_BLOCK_SIZE];
        for i in 0..sb.bitmap_blocks as u64 {
            let off = (i as usize) * AFS_BLOCK_SIZE;
            Self::read_block_raw(&dev, sb.bitmap_start + i, &mut bitmap_cache[off..off + AFS_BLOCK_SIZE])?;
        }
        let inode_blocks = sb.inode_count.div_ceil(AFS_INODES_PER_BLOCK as u32) as usize;
        let data_start = sb.data_start;
        Ok(Self {
            dev,
            sb,
            journal_replayed_on_mount: replayed,
            bitmap_cache,
            inode_block_cache: RefCell::new(vec![None; inode_blocks]),
            next_free_inode_hint: 2,
            next_free_block_hint: data_start,
        })
    }

    fn read_block_raw(dev: &BlockDevice, block_idx: u64, out: &mut [u8]) -> Result<(), &'static str> {
        let off = block_idx
            .checked_mul(AFS_BLOCK_SIZE as u64)
            .ok_or("AFS: Block offset overflow")?;
        dev.read_bytes(off, &mut out[..AFS_BLOCK_SIZE])
    }

    fn write_block_raw(dev: &mut BlockDevice, block_idx: u64, data: &[u8]) -> Result<(), &'static str> {
        let off = block_idx
            .checked_mul(AFS_BLOCK_SIZE as u64)
            .ok_or("AFS: Block offset overflow")?;
        dev.write_bytes(off, &data[..AFS_BLOCK_SIZE])
    }

    /// Checks WAL journal header; replays committed transactions and discards partial writes.
    fn replay_journal_if_needed(dev: &mut BlockDevice, sb: &AfsSuperblock) -> Result<bool, &'static str> {
        let mut jhdr = vec![0u8; AFS_BLOCK_SIZE];
        Self::read_block_raw(dev, sb.journal_start, &mut jhdr)?;
        if &jhdr[0..8] != AFS_JOURNAL_MAGIC {
            return Ok(false);
        }
        let state = le_u32(&jhdr, 16);
        if state == JOURNAL_STATE_EMPTY {
            return Ok(false);
        }
        let header_crc = le_u32(&jhdr, 148);
        if state != JOURNAL_STATE_COMMITTED || crc32(&jhdr[0..148]) != header_crc {
            // Uncommitted or torn WAL header — safely clear without touching home blocks.
            put_u32(&mut jhdr, 16, JOURNAL_STATE_EMPTY);
            put_u32(&mut jhdr, 20, 0);
            let hc = crc32(&jhdr[0..148]);
            put_u32(&mut jhdr, 148, hc);
            Self::write_block_raw(dev, sb.journal_start, &jhdr)?;
            dev.flush()?;
            return Ok(false);
        }

        let count = (le_u32(&jhdr, 20) as usize).min(AFS_MAX_JOURNAL_ENTRIES);
        let max_slots = (sb.journal_blocks as usize).saturating_sub(1);
        if count == 0 || count > max_slots {
            return Ok(false);
        }

        let expected_payload_crc = le_u32(&jhdr, 144);
        let mut targets = Vec::with_capacity(count);
        let mut payloads = Vec::with_capacity(count * AFS_BLOCK_SIZE);
        let mut tmp = vec![0u8; AFS_BLOCK_SIZE];
        for i in 0..count {
            let tgt = le_u64(&jhdr, 24 + i * 8);
            if tgt >= sb.total_blocks {
                return Err("AFS: WAL target block out of bounds");
            }
            targets.push(tgt);
            Self::read_block_raw(dev, sb.journal_start + 1 + i as u64, &mut tmp)?;
            payloads.extend_from_slice(&tmp);
        }

        if crc32(&payloads) != expected_payload_crc {
            // Payload checksum mismatch — discard corrupted WAL entry safely.
            put_u32(&mut jhdr, 16, JOURNAL_STATE_EMPTY);
            put_u32(&mut jhdr, 20, 0);
            let hc = crc32(&jhdr[0..148]);
            put_u32(&mut jhdr, 148, hc);
            Self::write_block_raw(dev, sb.journal_start, &jhdr)?;
            dev.flush()?;
            return Ok(false);
        }

        // Checkpoint all committed WAL blocks to their destination blocks!
        for (i, &tgt) in targets.iter().enumerate() {
            let off = i * AFS_BLOCK_SIZE;
            Self::write_block_raw(dev, tgt, &payloads[off..off + AFS_BLOCK_SIZE])?;
        }
        dev.flush()?;

        // Mark journal EMPTY after successful checkpoint.
        put_u32(&mut jhdr, 16, JOURNAL_STATE_EMPTY);
        put_u32(&mut jhdr, 20, 0);
        let hc = crc32(&jhdr[0..148]);
        put_u32(&mut jhdr, 148, hc);
        Self::write_block_raw(dev, sb.journal_start, &jhdr)?;
        dev.flush()?;
        Ok(true)
    }

    /// Commits a batch of `(target_block, 4096B_data)` metadata updates atomically through the WAL.
    fn commit_journal_tx(&mut self, mut writes: Vec<(u64, Vec<u8>)>) -> Result<(), &'static str> {
        if writes.is_empty() {
            return Ok(());
        }
        // Deduplicate by target_block keeping the latest write.
        let mut dedup: Vec<(u64, Vec<u8>)> = Vec::new();
        for (blk, data) in writes.drain(..) {
            if let Some(existing) = dedup.iter_mut().find(|(b, _)| *b == blk) {
                existing.1 = data;
            } else {
                dedup.push((blk, data));
            }
        }

        let max_slots = (self.sb.journal_blocks as usize)
            .saturating_sub(1)
            .min(AFS_MAX_JOURNAL_ENTRIES);

        // If batch exceeds WAL slot capacity, commit in safe chunks.
        for chunk in dedup.chunks(max_slots.max(1)) {
            self.sb.journal_seq = self.sb.journal_seq.wrapping_add(1);
            let seq = self.sb.journal_seq;

            // 1. Stage WRITING header
            let mut jhdr = vec![0u8; AFS_BLOCK_SIZE];
            jhdr[0..8].copy_from_slice(AFS_JOURNAL_MAGIC);
            put_u64(&mut jhdr, 8, seq);
            put_u32(&mut jhdr, 16, JOURNAL_STATE_WRITING);
            put_u32(&mut jhdr, 20, chunk.len() as u32);

            let mut all_payload = Vec::with_capacity(chunk.len() * AFS_BLOCK_SIZE);
            for (i, (tgt, data)) in chunk.iter().enumerate() {
                put_u64(&mut jhdr, 24 + i * 8, *tgt);
                Self::write_block_raw(&mut self.dev, self.sb.journal_start + 1 + i as u64, data)?;
                all_payload.extend_from_slice(&data[..AFS_BLOCK_SIZE]);
            }

            // 2. Write COMMITTED header + CRC32 and flush WAL
            let p_crc = crc32(&all_payload);
            put_u32(&mut jhdr, 16, JOURNAL_STATE_COMMITTED);
            put_u32(&mut jhdr, 144, p_crc);
            let h_crc = crc32(&jhdr[0..148]);
            put_u32(&mut jhdr, 148, h_crc);
            Self::write_block_raw(&mut self.dev, self.sb.journal_start, &jhdr)?;
            self.dev.flush()?;

            // 3. Checkpoint to final home blocks & synchronize in-RAM metadata caches
            let bm_start = self.sb.bitmap_start;
            let bm_end = bm_start + self.sb.bitmap_blocks as u64;
            let it_start = self.sb.inode_table_start;
            let it_blocks = self.sb.inode_count.div_ceil(AFS_INODES_PER_BLOCK as u32) as u64;
            let it_end = it_start + it_blocks;
            for (tgt, data) in chunk {
                Self::write_block_raw(&mut self.dev, *tgt, data)?;
                if *tgt >= bm_start && *tgt < bm_end {
                    let off = ((*tgt - bm_start) as usize) * AFS_BLOCK_SIZE;
                    if off + AFS_BLOCK_SIZE <= self.bitmap_cache.len() {
                        self.bitmap_cache[off..off + AFS_BLOCK_SIZE]
                            .copy_from_slice(&data[..AFS_BLOCK_SIZE]);
                    }
                } else if *tgt >= it_start && *tgt < it_end {
                    let idx = (*tgt - it_start) as usize;
                    let mut cache = self.inode_block_cache.borrow_mut();
                    if idx < cache.len() {
                        cache[idx] = Some(data[..AFS_BLOCK_SIZE].to_vec());
                    }
                }
            }
            self.dev.flush()?;

            // 4. Mark WAL EMPTY (idempotent home blocks already flushed, so skip redundant 3rd host fsync)
            put_u32(&mut jhdr, 16, JOURNAL_STATE_EMPTY);
            put_u32(&mut jhdr, 20, 0);
            let h_crc2 = crc32(&jhdr[0..148]);
            put_u32(&mut jhdr, 148, h_crc2);
            Self::write_block_raw(&mut self.dev, self.sb.journal_start, &jhdr)?;
        }
        Ok(())
    }

    #[inline]
    fn bitmap_get(bm: &[u8], blk: u64) -> bool {
        let byte_idx = (blk / 8) as usize;
        let bit = (blk % 8) as u8;
        byte_idx < bm.len() && ((bm[byte_idx] >> bit) & 1) != 0
    }

    #[inline]
    fn bitmap_set(bm: &mut [u8], blk: u64, used: bool) {
        let byte_idx = (blk / 8) as usize;
        let bit = (blk % 8) as u8;
        if byte_idx < bm.len() {
            if used {
                bm[byte_idx] |= 1 << bit;
            } else {
                bm[byte_idx] &= !(1 << bit);
            }
        }
    }

    fn load_bitmap(&self) -> Result<Vec<u8>, &'static str> {
        Ok(self.bitmap_cache.clone())
    }

    fn ensure_inode_block_cached(&self, it_blk_off: usize) -> Result<(), &'static str> {
        let needs_load = {
            let cache = self.inode_block_cache.borrow();
            it_blk_off >= cache.len() || cache[it_blk_off].is_none()
        };
        if needs_load {
            let mut blk = vec![0u8; AFS_BLOCK_SIZE];
            Self::read_block_raw(&self.dev, self.sb.inode_table_start + it_blk_off as u64, &mut blk)?;
            let mut cache = self.inode_block_cache.borrow_mut();
            if it_blk_off >= cache.len() {
                cache.resize(it_blk_off + 1, None);
            }
            cache[it_blk_off] = Some(blk);
        }
        Ok(())
    }

    fn read_inode(&self, inode_no: u32) -> Result<AfsInode, &'static str> {
        if inode_no == 0 || inode_no >= self.sb.inode_count {
            return Err("AFS: Inode number out of range");
        }
        let it_blk_off = (inode_no as usize) / AFS_INODES_PER_BLOCK;
        let slot = (inode_no as usize) % AFS_INODES_PER_BLOCK;
        self.ensure_inode_block_cached(it_blk_off)?;
        let cache = self.inode_block_cache.borrow();
        let blk = cache[it_blk_off].as_ref().ok_or("AFS: Missing inode block cache")?;
        AfsInode::decode(&blk[slot * AFS_INODE_SIZE..(slot + 1) * AFS_INODE_SIZE])
    }

    fn stage_inode_write(
        &self,
        inode: &AfsInode,
        tx: &mut Vec<(u64, Vec<u8>)>,
    ) -> Result<(), &'static str> {
        let it_blk_off = (inode.inode_no as usize) / AFS_INODES_PER_BLOCK;
        let blk_idx = self.sb.inode_table_start + it_blk_off as u64;
        let slot = (inode.inode_no as usize) % AFS_INODES_PER_BLOCK;
        let mut blk = if let Some((_, existing)) = tx.iter().rev().find(|(b, _)| *b == blk_idx) {
            existing.clone()
        } else {
            self.ensure_inode_block_cached(it_blk_off)?;
            self.inode_block_cache.borrow()[it_blk_off]
                .as_ref()
                .ok_or("AFS: Missing inode block cache")?
                .clone()
        };
        blk[slot * AFS_INODE_SIZE..(slot + 1) * AFS_INODE_SIZE].copy_from_slice(&inode.encode());
        tx.push((blk_idx, blk));
        Ok(())
    }

    fn alloc_free_inode(&mut self) -> Result<u32, &'static str> {
        let inode_blocks = self.sb.inode_count.div_ceil(AFS_INODES_PER_BLOCK as u32) as usize;
        let start_b = ((self.next_free_inode_hint as usize) / AFS_INODES_PER_BLOCK)
            .min(inode_blocks.saturating_sub(1));
        for pass in 0..2 {
            let range = if pass == 0 {
                start_b..inode_blocks
            } else {
                0..start_b
            };
            for b in range {
                self.ensure_inode_block_cached(b)?;
                let cache = self.inode_block_cache.borrow();
                let Some(blk) = cache[b].as_ref() else {
                    continue;
                };
                for s in 0..AFS_INODES_PER_BLOCK {
                    let ino = (b as u32) * (AFS_INODES_PER_BLOCK as u32) + (s as u32);
                    if ino <= self.sb.root_inode || ino >= self.sb.inode_count {
                        continue;
                    }
                    let kind = le_u16(blk, s * AFS_INODE_SIZE + 4);
                    if kind == INODE_KIND_FREE {
                        self.next_free_inode_hint = ino + 1;
                        return Ok(ino);
                    }
                }
            }
        }
        Err("AFS: No free inodes available")
    }

    fn alloc_blocks_from_bitmap(
        &mut self,
        bm: &mut [u8],
        count: u32,
    ) -> Result<Vec<AfsExtent>, &'static str> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let usable_end = self.sb.total_blocks.saturating_sub(1);
        let mut extents: Vec<AfsExtent> = Vec::new();
        let mut remaining = count;
        let mut logical = 0u32;
        let hint = self.next_free_block_hint.clamp(self.sb.data_start, usable_end);

        for pass in 0..2 {
            let (mut cur, end_limit) = if pass == 0 {
                (hint, usable_end)
            } else {
                (self.sb.data_start, hint)
            };
            while remaining > 0 && cur < end_limit {
                if !Self::bitmap_get(bm, cur) {
                    let run_start = cur;
                    let mut run_len = 0u32;
                    while remaining > 0 && cur < end_limit && !Self::bitmap_get(bm, cur) {
                        Self::bitmap_set(bm, cur, true);
                        cur += 1;
                        run_len += 1;
                        remaining -= 1;
                    }
                    extents.push(AfsExtent {
                        logical_block: logical,
                        block_count: run_len,
                        phys_block: run_start,
                    });
                    logical += run_len;
                    self.next_free_block_hint = cur;
                } else {
                    cur += 1;
                }
            }
            if remaining == 0 {
                break;
            }
        }

        if remaining > 0 {
            // Rollback allocated extents
            for e in &extents {
                for k in 0..e.block_count as u64 {
                    Self::bitmap_set(bm, e.phys_block + k, false);
                }
            }
            return Err("AFS: Disk full (not enough free data blocks)");
        }
        self.sb.free_blocks = self.sb.free_blocks.saturating_sub(count as u64);
        Ok(extents)
    }

    fn all_extents(&self, inode: &AfsInode) -> Result<Vec<AfsExtent>, &'static str> {
        let mut exts = inode.direct_extents();
        if inode.indirect_extent_block != 0 && (inode.flags & INODE_FLAG_INLINE) == 0 {
            let mut blk = vec![0u8; AFS_BLOCK_SIZE];
            Self::read_block_raw(&self.dev, inode.indirect_extent_block, &mut blk)?;
            let cnt = (le_u32(&blk, 0) as usize).min(255);
            let stored_crc = le_u32(&blk, 4);
            if crc32(&blk[16..16 + cnt * 16]) != stored_crc {
                return Err("AFS: Indirect extent block CRC32 mismatch");
            }
            for i in 0..cnt {
                let o = 16 + i * 16;
                exts.push(AfsExtent {
                    logical_block: le_u32(&blk, o),
                    block_count: le_u32(&blk, o + 4),
                    phys_block: le_u64(&blk, o + 8),
                });
            }
        }
        Ok(exts)
    }

    fn free_inode_blocks(&mut self, inode: &AfsInode, bm: &mut [u8]) -> Result<(), &'static str> {
        let exts = self.all_extents(inode)?;
        for e in exts {
            for k in 0..e.block_count as u64 {
                let b = e.phys_block + k;
                if b >= self.sb.data_start && b < self.sb.total_blocks - 1 && Self::bitmap_get(bm, b)
                {
                    Self::bitmap_set(bm, b, false);
                    self.sb.free_blocks = self.sb.free_blocks.saturating_add(1);
                    if b < self.next_free_block_hint {
                        self.next_free_block_hint = b;
                    }
                }
            }
        }
        if inode.indirect_extent_block != 0 {
            let b = inode.indirect_extent_block;
            if Self::bitmap_get(bm, b) {
                Self::bitmap_set(bm, b, false);
                self.sb.free_blocks = self.sb.free_blocks.saturating_add(1);
                if b < self.next_free_block_hint {
                    self.next_free_block_hint = b;
                }
            }
        }
        Ok(())
    }

    fn read_inode_data(&self, inode: &AfsInode) -> Result<Vec<u8>, &'static str> {
        let sz = (inode.size as usize).min(AFS_MAX_FILE_BYTES);
        if sz == 0 {
            return Ok(Vec::new());
        }
        if (inode.flags & INODE_FLAG_INLINE) != 0 {
            let n = sz.min(AFS_INLINE_CAP);
            return Ok(inode.inline_or_extents[..n].to_vec());
        }
        let exts = self.all_extents(inode)?;
        let mut out = vec![0u8; sz];
        let mut blk_buf = [0u8; AFS_BLOCK_SIZE];
        for e in exts {
            let dst_off = (e.logical_block as usize) * AFS_BLOCK_SIZE;
            if dst_off >= sz {
                continue;
            }
            let avail = sz - dst_off;
            let ext_bytes = (e.block_count as usize) * AFS_BLOCK_SIZE;
            let to_read = avail.min(ext_bytes);
            let full_bytes = to_read & !(AFS_BLOCK_SIZE - 1);
            if full_bytes > 0 {
                let phys_off = e.phys_block * (AFS_BLOCK_SIZE as u64);
                self.dev
                    .read_bytes(phys_off, &mut out[dst_off..dst_off + full_bytes])?;
            }
            let rem = to_read - full_bytes;
            if rem > 0 {
                let tail_blk = e.phys_block + (full_bytes / AFS_BLOCK_SIZE) as u64;
                Self::read_block_raw(&self.dev, tail_blk, &mut blk_buf)?;
                out[dst_off + full_bytes..dst_off + full_bytes + rem]
                    .copy_from_slice(&blk_buf[..rem]);
            }
        }
        Ok(out)
    }

    fn list_dir_inode(&self, dir_ino: u32) -> Result<Vec<(u32, u8, String)>, &'static str> {
        let inode = self.read_inode(dir_ino)?;
        if inode.kind != INODE_KIND_DIR {
            return Err("AFS: Path component is not a directory");
        }
        let data = self.read_inode_data(&inode)?;
        let mut entries = Vec::new();
        let mut pos = 0usize;
        while pos + 8 <= data.len() {
            let ino = le_u32(&data, pos);
            let rec_len = le_u16(&data, pos + 4) as usize;
            let name_len = data[pos + 6] as usize;
            let kind = data[pos + 7];
            if rec_len < 8 || pos + rec_len > data.len() {
                break;
            }
            if ino != 0 && name_len > 0 && 8 + name_len <= rec_len {
                if let Ok(name) = core::str::from_utf8(&data[pos + 8..pos + 8 + name_len]) {
                    entries.push((ino, kind, String::from(name)));
                }
            }
            pos += rec_len;
        }
        Ok(entries)
    }

    fn resolve_path_inode(&self, rel: &str, follow_last_symlink: bool) -> Result<AfsInode, &'static str> {
        self.resolve_path_depth(rel, follow_last_symlink, 0)
    }

    fn resolve_path_depth(
        &self,
        rel: &str,
        follow_last_symlink: bool,
        depth: u8,
    ) -> Result<AfsInode, &'static str> {
        if depth > 8 {
            return Err("AFS: Symlink loop limit exceeded");
        }
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return self.read_inode(self.sb.root_inode);
        }

        let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();
        let mut cur_ino = self.sb.root_inode;
        for (idx, part) in parts.iter().enumerate() {
            if *part == "." {
                continue;
            }
            let list = self.list_dir_inode(cur_ino)?;
            let found = list
                .iter()
                .find(|(_, _, n)| n == part)
                .or_else(|| list.iter().find(|(_, _, n)| n.eq_ignore_ascii_case(part)));
            let Some(&(child_ino, _, _)) = found else {
                return Err("AFS: Path not found");
            };
            let child = self.read_inode(child_ino)?;
            let is_last = idx + 1 == parts.len();
            if child.kind == INODE_KIND_SYMLINK && (!is_last || follow_last_symlink) {
                let target_bytes = self.read_inode_data(&child)?;
                let target = core::str::from_utf8(&target_bytes).map_err(|_| "AFS: Invalid UTF-8 symlink")?;
                let mut rebuilt = String::new();
                if target.starts_with('/') {
                    rebuilt.push_str(target.trim_start_matches('/'));
                } else {
                    for p in &parts[..idx] {
                        if !rebuilt.is_empty() {
                            rebuilt.push('/');
                        }
                        rebuilt.push_str(p);
                    }
                    if !rebuilt.is_empty() {
                        rebuilt.push('/');
                    }
                    rebuilt.push_str(target);
                }
                for p in &parts[idx + 1..] {
                    if !rebuilt.is_empty() {
                        rebuilt.push('/');
                    }
                    rebuilt.push_str(p);
                }
                return self.resolve_path_depth(&rebuilt, follow_last_symlink, depth + 1);
            }
            cur_ino = child_ino;
        }
        self.read_inode(cur_ino)
    }

    fn split_parent_leaf(rel: &str) -> Result<(&str, &str), &'static str> {
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Err("AFS: Invalid empty path");
        }
        if let Some(pos) = trimmed.rfind('/') {
            Ok((&trimmed[..pos], &trimmed[pos + 1..]))
        } else {
            Ok(("", trimmed))
        }
    }

    fn dir_read_block(
        &self,
        pblk: u64,
        tx: &[(u64, Vec<u8>)],
    ) -> Result<Vec<u8>, &'static str> {
        if let Some((_, existing)) = tx.iter().rev().find(|(b, _)| *b == pblk) {
            return Ok(existing.clone());
        }
        let mut blk = vec![0u8; AFS_BLOCK_SIZE];
        Self::read_block_raw(&self.dev, pblk, &mut blk)?;
        Ok(blk)
    }

    fn dir_add_entry(
        &mut self,
        parent: &mut AfsInode,
        child_ino: u32,
        child_kind: u8,
        name: &str,
        bm: &mut [u8],
        tx: &mut Vec<(u64, Vec<u8>)>,
    ) -> Result<(), &'static str> {
        let nb = name.as_bytes();
        if nb.is_empty() || nb.len() > 255 {
            return Err("AFS: Invalid filename length");
        }
        let need_len = (8 + nb.len() + 7) & !7;
        let exts = self.all_extents(parent)?;

        // Try inserting into existing directory blocks first
        for e in &exts {
            for k in 0..e.block_count {
                let pblk = e.phys_block + k as u64;
                let mut blk = self.dir_read_block(pblk, tx)?;
                let mut pos = 0usize;
                while pos + 8 <= AFS_BLOCK_SIZE {
                    let ino = le_u32(&blk, pos);
                    let rec_len = le_u16(&blk, pos + 4) as usize;
                    let nlen = blk[pos + 6] as usize;
                    if rec_len < 8 || pos + rec_len > AFS_BLOCK_SIZE {
                        break;
                    }
                    if ino == 0 && rec_len >= need_len {
                        // Reuse free slot (splitting remainder if >= 8 bytes)
                        let rem = rec_len - need_len;
                        let used_len = if rem >= 8 { need_len } else { rec_len };
                        put_u32(&mut blk, pos, child_ino);
                        put_u16(&mut blk, pos + 4, used_len as u16);
                        blk[pos + 6] = nb.len() as u8;
                        blk[pos + 7] = child_kind;
                        blk[pos + 8..pos + 8 + nb.len()].copy_from_slice(nb);
                        if rem >= 8 {
                            put_u32(&mut blk, pos + need_len, 0);
                            put_u16(&mut blk, pos + need_len + 4, rem as u16);
                            blk[pos + need_len + 6] = 0;
                            blk[pos + need_len + 7] = 0;
                        }
                        tx.push((pblk, blk));
                        return Ok(());
                    }
                    let actual_len = (8 + nlen + 7) & !7;
                    let slack = rec_len.saturating_sub(actual_len);
                    if ino != 0 && slack >= need_len {
                        // Shrink current record and append new record in its slack space
                        put_u16(&mut blk, pos + 4, actual_len as u16);
                        let npos = pos + actual_len;
                        put_u32(&mut blk, npos, child_ino);
                        put_u16(&mut blk, npos + 4, slack as u16);
                        blk[npos + 6] = nb.len() as u8;
                        blk[npos + 7] = child_kind;
                        blk[npos + 8..npos + 8 + nb.len()].copy_from_slice(nb);
                        tx.push((pblk, blk));
                        return Ok(());
                    }
                    pos += rec_len;
                }
            }
        }

        // Grow directory by allocating 1 new block
        let mut new_exts = self.alloc_blocks_from_bitmap(bm, 1)?;
        let new_blk = new_exts[0].phys_block;
        let mut blk = vec![0u8; AFS_BLOCK_SIZE];
        put_u32(&mut blk, 0, child_ino);
        put_u16(&mut blk, 4, AFS_BLOCK_SIZE as u16);
        blk[6] = nb.len() as u8;
        blk[7] = child_kind;
        blk[8..8 + nb.len()].copy_from_slice(nb);
        tx.push((new_blk, blk));

        let cur_blocks = (parent.size as usize).div_ceil(AFS_BLOCK_SIZE) as u32;
        new_exts[0].logical_block = cur_blocks;
        let mut all = exts;
        all.push(new_exts[0]);
        if all.len() > 8 {
            return Err("AFS: Directory extent limit reached");
        }
        parent.set_direct_extents(&all);
        parent.size = ((cur_blocks + 1) as u64) * (AFS_BLOCK_SIZE as u64);
        Ok(())
    }

    fn dir_remove_entry(
        &mut self,
        parent: &AfsInode,
        name: &str,
        tx: &mut Vec<(u64, Vec<u8>)>,
    ) -> Result<u32, &'static str> {
        let exts = self.all_extents(parent)?;
        for e in exts {
            for k in 0..e.block_count {
                let pblk = e.phys_block + k as u64;
                let mut blk = self.dir_read_block(pblk, tx)?;
                let mut pos = 0usize;
                while pos + 8 <= AFS_BLOCK_SIZE {
                    let ino = le_u32(&blk, pos);
                    let rec_len = le_u16(&blk, pos + 4) as usize;
                    let nlen = blk[pos + 6] as usize;
                    if rec_len < 8 || pos + rec_len > AFS_BLOCK_SIZE {
                        break;
                    }
                    if ino != 0 && 8 + nlen <= rec_len {
                        if let Ok(en) = core::str::from_utf8(&blk[pos + 8..pos + 8 + nlen]) {
                            if en == name || en.eq_ignore_ascii_case(name) {
                                put_u32(&mut blk, pos, 0);
                                blk[pos + 6] = 0;
                                blk[pos + 7] = 0;
                                tx.push((pblk, blk));
                                return Ok(ino);
                            }
                        }
                    }
                    pos += rec_len;
                }
            }
        }
        Err("AFS: Entry not found in directory")
    }

    fn stage_bitmap_and_sb(&self, bm: &[u8], tx: &mut Vec<(u64, Vec<u8>)>) {
        for i in 0..self.sb.bitmap_blocks as u64 {
            let off = (i as usize) * AFS_BLOCK_SIZE;
            tx.push((self.sb.bitmap_start + i, bm[off..off + AFS_BLOCK_SIZE].to_vec()));
        }
        tx.push((0, self.sb.encode()));
    }

    // ── Public VFS Operations ────────────────────────────────────────────────

    pub fn list_dir(&self, rel: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
        let dir = self.resolve_path_inode(rel, true)?;
        if dir.kind != INODE_KIND_DIR {
            return Err("AFS: Not a directory");
        }
        let raw = self.list_dir_inode(dir.inode_no)?;
        let mut out = Vec::with_capacity(raw.len());
        for (ino, _, name) in raw {
            if let Ok(child) = self.read_inode(ino) {
                out.push(VfsDirEntry {
                    name,
                    kind: child.node_kind(),
                    size: child.size as usize,
                });
            }
        }
        Ok(out)
    }

    pub fn stat(&self, rel: &str, follow_symlink: bool) -> Result<VfsMetadata, &'static str> {
        let ino = self.resolve_path_inode(rel, follow_symlink)?;
        let symlink_target = if ino.kind == INODE_KIND_SYMLINK {
            self.read_inode_data(&ino)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
        } else {
            None
        };
        Ok(VfsMetadata {
            kind: ino.node_kind(),
            size: ino.size,
            mode: ino.mode,
            uid: ino.uid,
            gid: ino.gid,
            inode: ino.inode_no as u64,
            mtime_utc: ino.mtime_utc,
            fs_kind: FsKind::Afs,
            symlink_target,
        })
    }

    pub fn read_file(&self, rel: &str) -> Result<Vec<u8>, &'static str> {
        let ino = self.resolve_path_inode(rel, true)?;
        if ino.kind == INODE_KIND_DIR {
            return Err("AFS: Cannot read directory as file");
        }
        self.read_inode_data(&ino)
    }

    pub fn write_file(
        &mut self,
        rel: &str,
        data: &[u8],
        uid: u32,
        gid: u32,
    ) -> Result<(), &'static str> {
        if data.len() > AFS_MAX_FILE_BYTES {
            return Err("AFS: File exceeds 32 MiB limit");
        }
        let (parent_rel, leaf) = Self::split_parent_leaf(rel)?;
        let mut parent = self.resolve_path_inode(parent_rel, true)?;
        if parent.kind != INODE_KIND_DIR {
            return Err("AFS: Parent is not a directory");
        }

        let existing = {
            let list = self.list_dir_inode(parent.inode_no)?;
            list.iter()
                .find(|(_, _, n)| n == leaf)
                .or_else(|| list.iter().find(|(_, _, n)| n.eq_ignore_ascii_case(leaf)))
                .map(|&(ino, _, _)| ino)
        };

        let mut bm = self.load_bitmap()?;
        let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
        let now = rtc::now_utc_epoch_secs();

        let (mut inode, is_new) = if let Some(ino_num) = existing {
            let mut old = self.read_inode(ino_num)?;
            if old.kind == INODE_KIND_DIR {
                return Err("AFS: Cannot overwrite directory with file");
            }
            self.free_inode_blocks(&old, &mut bm)?;
            old.indirect_extent_block = 0;
            old.mtime_utc = now;
            old.atime_utc = now;
            (old, false)
        } else {
            let ino_num = self.alloc_free_inode()?;
            self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);
            let mut fresh = AfsInode::empty(ino_num);
            fresh.kind = INODE_KIND_FILE;
            fresh.mode = 0o644;
            fresh.uid = uid;
            fresh.gid = gid;
            fresh.links_count = 1;
            fresh.ctime_utc = now;
            fresh.mtime_utc = now;
            fresh.atime_utc = now;
            (fresh, true)
        };

        inode.size = data.len() as u64;
        if data.len() <= AFS_INLINE_CAP {
            inode.flags |= INODE_FLAG_INLINE;
            inode.inline_or_extents = [0u8; 128];
            inode.inline_or_extents[..data.len()].copy_from_slice(data);
        } else {
            let blocks_needed = data.len().div_ceil(AFS_BLOCK_SIZE) as u32;
            let exts = self.alloc_blocks_from_bitmap(&mut bm, blocks_needed)?;
            // Write data payload blocks in bulk contiguous runs directly to newly allocated blocks
            let mut src_off = 0usize;
            let mut blk_buf = [0u8; AFS_BLOCK_SIZE];
            for e in &exts {
                if src_off >= data.len() {
                    break;
                }
                let ext_bytes = (e.block_count as usize) * AFS_BLOCK_SIZE;
                let avail = (data.len() - src_off).min(ext_bytes);
                let full_bytes = avail & !(AFS_BLOCK_SIZE - 1);
                if full_bytes > 0 {
                    let phys_off = e.phys_block * (AFS_BLOCK_SIZE as u64);
                    self.dev
                        .write_bytes(phys_off, &data[src_off..src_off + full_bytes])?;
                    src_off += full_bytes;
                }
                let rem = avail - full_bytes;
                if rem > 0 {
                    blk_buf.fill(0);
                    blk_buf[..rem].copy_from_slice(&data[src_off..src_off + rem]);
                    let tail_blk = e.phys_block + (full_bytes / AFS_BLOCK_SIZE) as u64;
                    Self::write_block_raw(&mut self.dev, tail_blk, &blk_buf)?;
                    src_off += rem;
                }
            }
            if exts.len() <= 8 {
                inode.set_direct_extents(&exts);
            } else {
                inode.set_direct_extents(&exts[..8]);
                let ind_ext = self.alloc_blocks_from_bitmap(&mut bm, 1)?;
                let ind_blk = ind_ext[0].phys_block;
                let rest = &exts[8..];
                if rest.len() > 255 {
                    return Err("AFS: File too fragmented (>263 extents)");
                }
                let mut ibuf = vec![0u8; AFS_BLOCK_SIZE];
                put_u32(&mut ibuf, 0, rest.len() as u32);
                for (i, e) in rest.iter().enumerate() {
                    let o = 16 + i * 16;
                    put_u32(&mut ibuf, o, e.logical_block);
                    put_u32(&mut ibuf, o + 4, e.block_count);
                    put_u64(&mut ibuf, o + 8, e.phys_block);
                }
                let ic = crc32(&ibuf[16..16 + rest.len() * 16]);
                put_u32(&mut ibuf, 4, ic);
                Self::write_block_raw(&mut self.dev, ind_blk, &ibuf)?;
                inode.indirect_extent_block = ind_blk;
            }
        }

        if is_new {
            self.dir_add_entry(&mut parent, inode.inode_no, INODE_KIND_FILE as u8, leaf, &mut bm, &mut tx)?;
            parent.mtime_utc = now;
            self.stage_inode_write(&parent, &mut tx)?;
        }
        self.stage_inode_write(&inode, &mut tx)?;
        self.stage_bitmap_and_sb(&bm, &mut tx);
        self.commit_journal_tx(tx)
    }

    /// Reads up to `out.len()` bytes of `rel` starting at byte `offset` without loading the entire file.
    /// Returns `(bytes_read, total_file_size)`.
    pub fn read_file_range(
        &self,
        rel: &str,
        offset: usize,
        out: &mut [u8],
    ) -> Result<(usize, usize), &'static str> {
        let inode = self.resolve_path_inode(rel, true)?;
        if inode.kind == INODE_KIND_DIR {
            return Err("AFS: Cannot read directory as file");
        }
        let total_sz = (inode.size as usize).min(AFS_MAX_FILE_BYTES);
        if offset >= total_sz || out.is_empty() {
            return Ok((0, total_sz));
        }
        let want = (total_sz - offset).min(out.len());
        if (inode.flags & INODE_FLAG_INLINE) != 0 {
            let end = (offset + want).min(AFS_INLINE_CAP);
            let n = end.saturating_sub(offset);
            out[..n].copy_from_slice(&inode.inline_or_extents[offset..offset + n]);
            return Ok((n, total_sz));
        }
        let exts = self.all_extents(&inode)?;
        let req_end = offset + want;
        let mut blk_buf = [0u8; AFS_BLOCK_SIZE];
        for e in exts {
            let ext_start = (e.logical_block as usize) * AFS_BLOCK_SIZE;
            let ext_end = ext_start + (e.block_count as usize) * AFS_BLOCK_SIZE;
            if ext_end <= offset || ext_start >= req_end {
                continue;
            }
            let ov_start = offset.max(ext_start);
            let ov_end = req_end.min(ext_end);
            let rel_in_ext = ov_start - ext_start;
            let copy_len = ov_end - ov_start;
            let dst_off = ov_start - offset;

            if (rel_in_ext % AFS_BLOCK_SIZE) == 0 && (copy_len % AFS_BLOCK_SIZE) == 0 {
                let phys_off = e.phys_block * (AFS_BLOCK_SIZE as u64) + rel_in_ext as u64;
                self.dev
                    .read_bytes(phys_off, &mut out[dst_off..dst_off + copy_len])?;
            } else {
                let mut cur = ov_start;
                while cur < ov_end {
                    let blk_off = (cur - ext_start) / AFS_BLOCK_SIZE;
                    let in_blk = (cur - ext_start) % AFS_BLOCK_SIZE;
                    let rem = ov_end - cur;
                    if in_blk == 0 && rem >= AFS_BLOCK_SIZE {
                        let full = rem & !(AFS_BLOCK_SIZE - 1);
                        let phys_off =
                            (e.phys_block + blk_off as u64) * (AFS_BLOCK_SIZE as u64);
                        let d = cur - offset;
                        self.dev.read_bytes(phys_off, &mut out[d..d + full])?;
                        cur += full;
                    } else {
                        Self::read_block_raw(&self.dev, e.phys_block + blk_off as u64, &mut blk_buf)?;
                        let take = (AFS_BLOCK_SIZE - in_blk).min(rem);
                        let d = cur - offset;
                        out[d..d + take].copy_from_slice(&blk_buf[in_blk..in_blk + take]);
                        cur += take;
                    }
                }
            }
        }
        Ok((want, total_sz))
    }

    /// Streams a chunk of a large file into pre-allocated extents so Ring 3 can yield between chunks
    /// without stalling hardware IRQs or allocating multi-megabyte buffers.
    #[allow(clippy::too_many_arguments)]
    pub fn write_file_chunk(
        &mut self,
        rel: &str,
        offset: usize,
        chunk: &[u8],
        total_size_hint: usize,
        truncate_first: bool,
        uid: u32,
        gid: u32,
    ) -> Result<(), &'static str> {
        if total_size_hint > AFS_MAX_FILE_BYTES
            || offset.saturating_add(chunk.len()) > AFS_MAX_FILE_BYTES
        {
            return Err("AFS: File exceeds 32 MiB limit");
        }
        if truncate_first && (total_size_hint <= AFS_INLINE_CAP || total_size_hint <= chunk.len()) {
            return self.write_file(rel, chunk, uid, gid);
        }

        if truncate_first {
            let (parent_rel, leaf) = Self::split_parent_leaf(rel)?;
            let mut parent = self.resolve_path_inode(parent_rel, true)?;
            if parent.kind != INODE_KIND_DIR {
                return Err("AFS: Parent is not a directory");
            }
            let existing = {
                let list = self.list_dir_inode(parent.inode_no)?;
                list.iter()
                    .find(|(_, _, n)| n == leaf)
                    .or_else(|| list.iter().find(|(_, _, n)| n.eq_ignore_ascii_case(leaf)))
                    .map(|&(ino, _, _)| ino)
            };

            let mut bm = self.load_bitmap()?;
            let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
            let now = rtc::now_utc_epoch_secs();

            let (mut inode, is_new) = if let Some(ino_num) = existing {
                let mut old = self.read_inode(ino_num)?;
                if old.kind == INODE_KIND_DIR {
                    return Err("AFS: Cannot overwrite directory with file");
                }
                self.free_inode_blocks(&old, &mut bm)?;
                old.indirect_extent_block = 0;
                old.mtime_utc = now;
                old.atime_utc = now;
                (old, false)
            } else {
                let ino_num = self.alloc_free_inode()?;
                self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);
                let mut fresh = AfsInode::empty(ino_num);
                fresh.kind = INODE_KIND_FILE;
                fresh.mode = 0o644;
                fresh.uid = uid;
                fresh.gid = gid;
                fresh.links_count = 1;
                fresh.ctime_utc = now;
                fresh.mtime_utc = now;
                fresh.atime_utc = now;
                (fresh, true)
            };

            let alloc_sz = total_size_hint.max(offset + chunk.len());
            inode.size = alloc_sz as u64;
            let blocks_needed = alloc_sz.div_ceil(AFS_BLOCK_SIZE) as u32;
            let exts = self.alloc_blocks_from_bitmap(&mut bm, blocks_needed)?;

            if exts.len() <= 8 {
                inode.set_direct_extents(&exts);
            } else {
                inode.set_direct_extents(&exts[..8]);
                let ind_ext = self.alloc_blocks_from_bitmap(&mut bm, 1)?;
                let ind_blk = ind_ext[0].phys_block;
                let rest = &exts[8..];
                if rest.len() > 255 {
                    return Err("AFS: File too fragmented (>263 extents)");
                }
                let mut ibuf = vec![0u8; AFS_BLOCK_SIZE];
                put_u32(&mut ibuf, 0, rest.len() as u32);
                for (i, e) in rest.iter().enumerate() {
                    let o = 16 + i * 16;
                    put_u32(&mut ibuf, o, e.logical_block);
                    put_u32(&mut ibuf, o + 4, e.block_count);
                    put_u64(&mut ibuf, o + 8, e.phys_block);
                }
                let ic = crc32(&ibuf[16..16 + rest.len() * 16]);
                put_u32(&mut ibuf, 4, ic);
                Self::write_block_raw(&mut self.dev, ind_blk, &ibuf)?;
                inode.indirect_extent_block = ind_blk;
            }

            if !chunk.is_empty() {
                self.write_slice_to_extents(&exts, offset, chunk)?;
            }

            if is_new {
                self.dir_add_entry(
                    &mut parent,
                    inode.inode_no,
                    INODE_KIND_FILE as u8,
                    leaf,
                    &mut bm,
                    &mut tx,
                )?;
                parent.mtime_utc = now;
                self.stage_inode_write(&parent, &mut tx)?;
            }
            self.stage_inode_write(&inode, &mut tx)?;
            self.stage_bitmap_and_sb(&bm, &mut tx);
            return self.commit_journal_tx(tx);
        }

        // Subsequent chunk into pre-allocated extents (zero WAL metadata overhead!)
        let inode = self.resolve_path_inode(rel, true)?;
        if inode.kind == INODE_KIND_DIR {
            return Err("AFS: Cannot write chunk to directory");
        }
        let exts = self.all_extents(&inode)?;
        if !chunk.is_empty() {
            self.write_slice_to_extents(&exts, offset, chunk)?;
        }
        if offset.saturating_add(chunk.len()) >= inode.size as usize {
            self.dev.flush()?;
        }
        Ok(())
    }

    fn write_slice_to_extents(
        &mut self,
        exts: &[AfsExtent],
        offset: usize,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let req_end = offset + data.len();
        let mut blk_buf = [0u8; AFS_BLOCK_SIZE];
        for e in exts {
            let ext_start = (e.logical_block as usize) * AFS_BLOCK_SIZE;
            let ext_end = ext_start + (e.block_count as usize) * AFS_BLOCK_SIZE;
            if ext_end <= offset || ext_start >= req_end {
                continue;
            }
            let ov_start = offset.max(ext_start);
            let ov_end = req_end.min(ext_end);
            let mut cur = ov_start;
            while cur < ov_end {
                let blk_off = (cur - ext_start) / AFS_BLOCK_SIZE;
                let in_blk = (cur - ext_start) % AFS_BLOCK_SIZE;
                let rem = ov_end - cur;
                let s = cur - offset;
                if in_blk == 0 && rem >= AFS_BLOCK_SIZE {
                    let full = rem & !(AFS_BLOCK_SIZE - 1);
                    let phys_off = (e.phys_block + blk_off as u64) * (AFS_BLOCK_SIZE as u64);
                    self.dev.write_bytes(phys_off, &data[s..s + full])?;
                    cur += full;
                } else {
                    let pblk = e.phys_block + blk_off as u64;
                    if in_blk > 0 {
                        Self::read_block_raw(&self.dev, pblk, &mut blk_buf)?;
                    } else {
                        blk_buf.fill(0);
                    }
                    let take = (AFS_BLOCK_SIZE - in_blk).min(rem);
                    blk_buf[in_blk..in_blk + take].copy_from_slice(&data[s..s + take]);
                    Self::write_block_raw(&mut self.dev, pblk, &blk_buf)?;
                    cur += take;
                }
            }
        }
        Ok(())
    }

    /// Atomically renames or moves a file, directory, or symlink in O(1) metadata time (single WAL tx).
    pub fn rename(&mut self, old_rel: &str, new_rel: &str) -> Result<(), &'static str> {
        let old_clean = old_rel.trim().trim_matches('/');
        let new_clean = new_rel.trim().trim_matches('/');
        if old_clean.is_empty() || new_clean.is_empty() {
            return Err("AFS: Cannot rename root or empty path");
        }
        if old_clean == new_clean {
            return Ok(());
        }

        let (old_parent_rel, old_leaf) = Self::split_parent_leaf(old_clean)?;
        let (new_parent_rel, new_leaf) = Self::split_parent_leaf(new_clean)?;
        if new_leaf.is_empty() || new_leaf.len() > 255 || new_leaf.contains('/') {
            return Err("AFS: Invalid destination filename");
        }

        let mut old_parent = self.resolve_path_inode(old_parent_rel, true)?;
        if old_parent.kind != INODE_KIND_DIR {
            return Err("AFS: Source parent is not a directory");
        }
        let old_list = self.list_dir_inode(old_parent.inode_no)?;
        let Some((target_ino_no, _, actual_old_leaf)) = old_list
            .iter()
            .find(|(_, _, n)| n == old_leaf)
            .or_else(|| old_list.iter().find(|(_, _, n)| n.eq_ignore_ascii_case(old_leaf)))
            .cloned()
        else {
            return Err("AFS: Source path not found");
        };

        let mut target = self.read_inode(target_ino_no)?;
        if target.inode_no == self.sb.root_inode {
            return Err("AFS: Cannot rename root directory");
        }

        // Prevent moving a directory into itself or any of its own descendants
        if target.kind == INODE_KIND_DIR
            && new_clean.len() > old_clean.len()
            && new_clean[..old_clean.len()].eq_ignore_ascii_case(old_clean)
            && new_clean.as_bytes()[old_clean.len()] == b'/'
        {
            return Err("AFS: Cannot move directory into itself");
        }

        let same_parent = old_parent_rel.eq_ignore_ascii_case(new_parent_rel);
        let mut new_parent = if same_parent {
            old_parent.clone()
        } else {
            let np = self.resolve_path_inode(new_parent_rel, true)?;
            if np.kind != INODE_KIND_DIR {
                return Err("AFS: Destination parent is not a directory");
            }
            np
        };

        let mut bm = self.load_bitmap()?;
        let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
        let now = rtc::now_utc_epoch_secs();
        let mut bitmap_dirty = false;

        // Check if destination name already exists (allow case-only rename of the exact same inode!)
        let new_list = self.list_dir_inode(new_parent.inode_no)?;
        if let Some((exist_ino_no, _, exist_name)) = new_list
            .iter()
            .find(|(_, _, n)| n == new_leaf)
            .cloned()
        {
            if exist_ino_no != target.inode_no {
                let exist_ino = self.read_inode(exist_ino_no)?;
                if exist_ino.kind == INODE_KIND_DIR || target.kind == INODE_KIND_DIR {
                    return Err("AFS: Destination already exists");
                }
                let _ = self.dir_remove_entry(&new_parent, &exist_name, &mut tx)?;
                self.free_inode_blocks(&exist_ino, &mut bm)?;
                let cleared = AfsInode::empty(exist_ino.inode_no);
                self.sb.free_inodes = self.sb.free_inodes.saturating_add(1);
                if exist_ino.inode_no < self.next_free_inode_hint {
                    self.next_free_inode_hint = exist_ino.inode_no;
                }
                self.stage_inode_write(&cleared, &mut tx)?;
                bitmap_dirty = true;
            }
        }

        if same_parent {
            let _ = self.dir_remove_entry(&old_parent, &actual_old_leaf, &mut tx)?;
            let prev_free = self.sb.free_blocks;
            self.dir_add_entry(
                &mut old_parent,
                target.inode_no,
                target.kind as u8,
                new_leaf,
                &mut bm,
                &mut tx,
            )?;
            if self.sb.free_blocks != prev_free {
                bitmap_dirty = true;
            }
            old_parent.mtime_utc = now;
            self.stage_inode_write(&old_parent, &mut tx)?;
        } else {
            let _ = self.dir_remove_entry(&old_parent, &actual_old_leaf, &mut tx)?;
            let prev_free = self.sb.free_blocks;
            self.dir_add_entry(
                &mut new_parent,
                target.inode_no,
                target.kind as u8,
                new_leaf,
                &mut bm,
                &mut tx,
            )?;
            if self.sb.free_blocks != prev_free {
                bitmap_dirty = true;
            }
            if target.kind == INODE_KIND_DIR {
                old_parent.links_count = old_parent.links_count.saturating_sub(1);
                new_parent.links_count = new_parent.links_count.saturating_add(1);
            }
            old_parent.mtime_utc = now;
            new_parent.mtime_utc = now;
            self.stage_inode_write(&old_parent, &mut tx)?;
            self.stage_inode_write(&new_parent, &mut tx)?;
        }

        target.ctime_utc = now;
        self.stage_inode_write(&target, &mut tx)?;
        if bitmap_dirty {
            self.stage_bitmap_and_sb(&bm, &mut tx);
        }
        self.commit_journal_tx(tx)
    }

    pub fn create_dir(&mut self, rel: &str, uid: u32, gid: u32) -> Result<(), &'static str> {
        let (parent_rel, leaf) = Self::split_parent_leaf(rel)?;
        let mut parent = self.resolve_path_inode(parent_rel, true)?;
        if parent.kind != INODE_KIND_DIR {
            return Err("AFS: Parent is not a directory");
        }
        if self
            .list_dir_inode(parent.inode_no)?
            .iter()
            .any(|(_, _, n)| n == leaf)
        {
            return Ok(());
        }

        let mut bm = self.load_bitmap()?;
        let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
        let now = rtc::now_utc_epoch_secs();

        let dir_ino_num = self.alloc_free_inode()?;
        let dir_ext = self.alloc_blocks_from_bitmap(&mut bm, 1)?;
        self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);

        let mut dir_blk = vec![0u8; AFS_BLOCK_SIZE];
        put_u32(&mut dir_blk, 0, 0);
        put_u16(&mut dir_blk, 4, AFS_BLOCK_SIZE as u16);
        tx.push((dir_ext[0].phys_block, dir_blk));

        let mut dir_ino = AfsInode::empty(dir_ino_num);
        dir_ino.kind = INODE_KIND_DIR;
        dir_ino.mode = 0o755;
        dir_ino.uid = uid;
        dir_ino.gid = gid;
        dir_ino.links_count = 2;
        dir_ino.size = AFS_BLOCK_SIZE as u64;
        dir_ino.ctime_utc = now;
        dir_ino.mtime_utc = now;
        dir_ino.atime_utc = now;
        dir_ino.set_direct_extents(&dir_ext);

        self.dir_add_entry(&mut parent, dir_ino_num, INODE_KIND_DIR as u8, leaf, &mut bm, &mut tx)?;
        parent.links_count = parent.links_count.saturating_add(1);
        parent.mtime_utc = now;

        self.stage_inode_write(&dir_ino, &mut tx)?;
        self.stage_inode_write(&parent, &mut tx)?;
        self.stage_bitmap_and_sb(&bm, &mut tx);
        self.commit_journal_tx(tx)
    }

    pub fn create_symlink(
        &mut self,
        link_rel: &str,
        target: &str,
        uid: u32,
        gid: u32,
    ) -> Result<(), &'static str> {
        let tb = target.as_bytes();
        if tb.is_empty() || tb.len() > 1024 {
            return Err("AFS: Invalid symlink target length");
        }
        let (parent_rel, leaf) = Self::split_parent_leaf(link_rel)?;
        let mut parent = self.resolve_path_inode(parent_rel, true)?;
        if parent.kind != INODE_KIND_DIR {
            return Err("AFS: Parent is not a directory");
        }
        if self
            .list_dir_inode(parent.inode_no)?
            .iter()
            .any(|(_, _, n)| n == leaf)
        {
            return Err("AFS: Destination path already exists");
        }

        let mut bm = self.load_bitmap()?;
        let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
        let now = rtc::now_utc_epoch_secs();

        let sym_no = self.alloc_free_inode()?;
        self.sb.free_inodes = self.sb.free_inodes.saturating_sub(1);
        let mut sym = AfsInode::empty(sym_no);
        sym.kind = INODE_KIND_SYMLINK;
        sym.mode = 0o777;
        sym.uid = uid;
        sym.gid = gid;
        sym.links_count = 1;
        sym.size = tb.len() as u64;
        sym.ctime_utc = now;
        sym.mtime_utc = now;
        sym.atime_utc = now;
        if tb.len() <= AFS_INLINE_CAP {
            sym.flags |= INODE_FLAG_INLINE;
            sym.inline_or_extents[..tb.len()].copy_from_slice(tb);
        } else {
            let exts = self.alloc_blocks_from_bitmap(&mut bm, 1)?;
            let mut blk = vec![0u8; AFS_BLOCK_SIZE];
            blk[..tb.len()].copy_from_slice(tb);
            Self::write_block_raw(&mut self.dev, exts[0].phys_block, &blk)?;
            sym.set_direct_extents(&exts);
        }

        self.dir_add_entry(&mut parent, sym_no, INODE_KIND_SYMLINK as u8, leaf, &mut bm, &mut tx)?;
        parent.mtime_utc = now;
        self.stage_inode_write(&sym, &mut tx)?;
        self.stage_inode_write(&parent, &mut tx)?;
        self.stage_bitmap_and_sb(&bm, &mut tx);
        self.commit_journal_tx(tx)
    }

    pub fn remove(&mut self, rel: &str) -> Result<(), &'static str> {
        let (parent_rel, leaf) = Self::split_parent_leaf(rel)?;
        let mut parent = self.resolve_path_inode(parent_rel, true)?;
        let target = self.resolve_path_inode(rel, false)?;
        if target.inode_no == self.sb.root_inode {
            return Err("AFS: Cannot remove root directory");
        }
        if target.kind == INODE_KIND_DIR && !self.list_dir_inode(target.inode_no)?.is_empty() {
            return Err("AFS: Directory is not empty");
        }

        let mut bm = self.load_bitmap()?;
        let mut tx: Vec<(u64, Vec<u8>)> = Vec::new();
        let now = rtc::now_utc_epoch_secs();

        let _ = self.dir_remove_entry(&parent, leaf, &mut tx)?;
        self.free_inode_blocks(&target, &mut bm)?;

        let cleared = AfsInode::empty(target.inode_no);
        self.sb.free_inodes = self.sb.free_inodes.saturating_add(1);
        if target.inode_no < self.next_free_inode_hint {
            self.next_free_inode_hint = target.inode_no;
        }
        if target.kind == INODE_KIND_DIR {
            parent.links_count = parent.links_count.saturating_sub(1);
        }
        parent.mtime_utc = now;

        self.stage_inode_write(&cleared, &mut tx)?;
        self.stage_inode_write(&parent, &mut tx)?;
        self.stage_bitmap_and_sb(&bm, &mut tx);
        self.commit_journal_tx(tx)
    }

    pub fn chmod(&mut self, rel: &str, mode: u16) -> Result<(), &'static str> {
        let mut ino = self.resolve_path_inode(rel, true)?;
        ino.mode = mode & 0o777;
        ino.ctime_utc = rtc::now_utc_epoch_secs();
        let mut tx = Vec::new();
        self.stage_inode_write(&ino, &mut tx)?;
        self.commit_journal_tx(tx)
    }

    pub fn chown(&mut self, rel: &str, uid: u32, gid: u32) -> Result<(), &'static str> {
        let mut ino = self.resolve_path_inode(rel, true)?;
        ino.uid = uid;
        ino.gid = gid;
        ino.ctime_utc = rtc::now_utc_epoch_secs();
        let mut tx = Vec::new();
        self.stage_inode_write(&ino, &mut tx)?;
        self.commit_journal_tx(tx)
    }

    pub fn sync(&mut self) -> Result<(), &'static str> {
        let sb_bytes = self.sb.encode();
        Self::write_block_raw(&mut self.dev, 0, &sb_bytes)?;
        Self::write_block_raw(&mut self.dev, self.sb.total_blocks - 1, &sb_bytes)?;
        self.dev.flush()
    }

    /// Audits primary & backup superblocks, inode CRCs, and free-block bitmap accounting.
    pub fn fsck(&self) -> Result<AfsFsckReport, &'static str> {
        let mut blk0 = vec![0u8; AFS_BLOCK_SIZE];
        let mut bkp = vec![0u8; AFS_BLOCK_SIZE];
        let sb_ok = Self::read_block_raw(&self.dev, 0, &mut blk0).is_ok()
            && AfsSuperblock::decode(&blk0).is_ok();
        let bkp_ok = Self::read_block_raw(&self.dev, self.sb.total_blocks - 1, &mut bkp).is_ok()
            && AfsSuperblock::decode(&bkp).is_ok();

        let mut inodes_checked = 0u32;
        let mut corrupt_inodes = 0u32;
        for ino in 1..self.sb.inode_count {
            match self.read_inode(ino) {
                Ok(i) if i.kind != INODE_KIND_FREE => inodes_checked += 1,
                Ok(_) => {}
                Err(_) => corrupt_inodes += 1,
            }
        }

        let bm = self.load_bitmap()?;
        let usable_end = self.sb.total_blocks.saturating_sub(1);
        let mut used = 0u64;
        let mut free_actual = 0u64;
        for b in self.sb.data_start..usable_end {
            if Self::bitmap_get(&bm, b) {
                used += 1;
            } else {
                free_actual += 1;
            }
        }

        let ok = sb_ok && corrupt_inodes == 0 && free_actual == self.sb.free_blocks;
        Ok(AfsFsckReport {
            superblock_ok: sb_ok,
            backup_superblock_ok: bkp_ok,
            journal_replayed: self.journal_replayed_on_mount,
            inodes_checked,
            corrupt_inodes,
            used_blocks_verified: used,
            free_blocks_reported: self.sb.free_blocks,
            free_blocks_actual: free_actual,
            ok,
        })
    }

    pub fn capacity_bytes(&self) -> (u64, u64) {
        let total = self.sb.total_blocks * (AFS_BLOCK_SIZE as u64);
        let free = self.sb.free_blocks * (AFS_BLOCK_SIZE as u64);
        (total, free)
    }

    pub fn volume_label(&self) -> &str {
        &self.sb.label
    }

    pub fn summary_line(&self) -> String {
        let total_kib = (self.sb.total_blocks * (AFS_BLOCK_SIZE as u64)) / 1024;
        let free_kib = (self.sb.free_blocks * (AFS_BLOCK_SIZE as u64)) / 1024;
        format!(
            "AFS '{}' | {} KiB total ({} KiB free) | inodes={}/{} | wal_seq={}",
            self.sb.label,
            total_kib,
            free_kib,
            self.sb.inode_count - self.sb.free_inodes,
            self.sb.inode_count,
            self.sb.journal_seq
        )
    }
}

/// Runs an in-memory AFS + WAL crash-recovery self-test during kernel boot.
pub fn self_test() -> bool {
    let mem = vec![0u8; 512 * 1024]; // 512 KiB test volume (128 blocks)
    let dev = BlockDevice::from_mem(mem, None);
    let mut vol = match AfsVolume::format(dev, "AFS_SELFTEST") {
        Ok(v) => v,
        Err(_) => return false,
    };

    if vol.create_dir("docs", 1000, 1000).is_err() {
        return false;
    }
    if vol.write_file("docs/hello.txt", b"Artan AFS Journaled!", 1000, 1000).is_err() {
        return false;
    }
    if vol.chmod("docs/hello.txt", 0o600).is_err() {
        return false;
    }
    if vol.create_symlink("latest", "docs/hello.txt", 1000, 1000).is_err() {
        return false;
    }
    if vol.read_file("latest").as_deref() != Ok(b"Artan AFS Journaled!".as_slice()) {
        return false;
    }
    // Verify O(1) metadata rename + rename back
    if vol.rename("docs/hello.txt", "docs/moved.txt").is_err() {
        return false;
    }
    if vol.read_file("docs/moved.txt").as_deref() != Ok(b"Artan AFS Journaled!".as_slice()) {
        return false;
    }
    if vol.rename("docs/moved.txt", "docs/hello.txt").is_err() {
        return false;
    }

    // Simulate power loss AFTER WAL commit of an updated inode (`chmod 0o644`), BEFORE checkpoint!
    let mut ino = match vol.resolve_path_inode("docs/hello.txt", true) {
        Ok(i) => i,
        Err(_) => return false,
    };
    ino.mode = 0o644;
    let blk_idx = vol.sb.inode_table_start + (ino.inode_no as u64) / (AFS_INODES_PER_BLOCK as u64);
    let slot = (ino.inode_no as usize) % AFS_INODES_PER_BLOCK;
    let mut patched_blk = vec![0u8; AFS_BLOCK_SIZE];
    if AfsVolume::read_block_raw(&vol.dev, blk_idx, &mut patched_blk).is_err() {
        return false;
    }
    patched_blk[slot * AFS_INODE_SIZE..(slot + 1) * AFS_INODE_SIZE].copy_from_slice(&ino.encode());

    // Write committed WAL slot WITHOUT modifying home `blk_idx`
    let mut jhdr = vec![0u8; AFS_BLOCK_SIZE];
    jhdr[0..8].copy_from_slice(AFS_JOURNAL_MAGIC);
    put_u64(&mut jhdr, 8, vol.sb.journal_seq + 1);
    put_u32(&mut jhdr, 16, JOURNAL_STATE_COMMITTED);
    put_u32(&mut jhdr, 20, 1);
    put_u64(&mut jhdr, 24, blk_idx);
    put_u32(&mut jhdr, 144, crc32(&patched_blk));
    let hc = crc32(&jhdr[0..148]);
    put_u32(&mut jhdr, 148, hc);
    if AfsVolume::write_block_raw(&mut vol.dev, vol.sb.journal_start + 1, &patched_blk).is_err()
        || AfsVolume::write_block_raw(&mut vol.dev, vol.sb.journal_start, &jhdr).is_err()
    {
        return false;
    }

    // Remount from raw bytes — WAL replay must restore mode `0o644` and pass fsck!
    let raw = match vol.dev.mem_bytes() {
        Some(b) => b.to_vec(),
        None => return false,
    };
    let remounted = match AfsVolume::mount(BlockDevice::from_mem(raw, None)) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let st = match remounted.stat("docs/hello.txt", true) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let fsck = match remounted.fsck() {
        Ok(r) => r,
        Err(_) => return false,
    };
    remounted.journal_replayed_on_mount && st.mode == 0o644 && fsck.ok
}
