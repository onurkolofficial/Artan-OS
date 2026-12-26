//! # Native Linux `ext4` (ext2/ext3 Compatible) Filesystem Driver (`kernel/src/fs/ext4.rs`)
//!
//! Phase 20A pure `#![no_std]` `ext4` filesystem driver supporting:
//! - Superblock (`0x400`, magic `0xEF53`), 1 KiB / 2 KiB / 4 KiB block sizes,
//! - 32-byte & 64-byte (`INCOMPAT_64BIT`) Block Group Descriptors (`BGDT`),
//! - Full **Extent Tree (`EXT4_EXTENTS_FL`, `eh_magic = 0xF30A`, depth 0..4)** AND
//!   classic ext2/ext3 Direct + Singly/Doubly Indirect block maps,
//! - Linear & HTree (`ext4_dir_entry_2`) directory traversal,
//! - Fast inline (`<= 60 B`) & block-backed **Symbolic Links**,
//! - Full POSIX permissions (`mode`, `uid`, `gid`, `chmod`, `chown`) and
//!   **persistent Read/Write** (`write_file`, `create_dir`, `remove`, `create_symlink`)
//!   on standard non-`metadata_csum` ext4 volumes (automatic safe R/O guard when
//!   `RO_COMPAT_METADATA_CSUM` is active on external Linux disks).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::rtc;
use crate::fs::block::BlockDevice;
use crate::fs::{FsKind, VfsDirEntry, VfsMetadata, VfsNodeKind};

const EXT4_MAGIC: u16 = 0xEF53;
const EXT4_ROOT_INO: u32 = 2;
const EXT4_EXTENTS_FL: u32 = 0x0008_0000;
const EXT4_EXT_MAGIC: u16 = 0xF30A;
const EXT4_INCOMPAT_64BIT: u32 = 0x0080;
const EXT4_RO_COMPAT_METADATA_CSUM: u32 = 0x0400;
const MAX_EXT4_FILE_BYTES: usize = 32 * 1024 * 1024;

const S_IFMT: u16 = 0xF000;
const S_IFREG: u16 = 0x8000;
const S_IFDIR: u16 = 0x4000;
const S_IFLNK: u16 = 0xA000;

const FT_REG_FILE: u8 = 1;
const FT_DIR: u8 = 2;
const FT_SYMLINK: u8 = 7;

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

#[derive(Debug, Clone, Copy)]
struct GroupDesc {
    block_bitmap: u64,
    inode_bitmap: u64,
    inode_table: u64,
    free_blocks: u32,
    free_inodes: u32,
    used_dirs: u32,
}

#[derive(Debug, Clone)]
struct Ext4Inode {
    ino: u32,
    mode: u16,
    uid: u32,
    gid: u32,
    size: u64,
    atime: u32,
    ctime: u32,
    mtime: u32,
    links_count: u16,
    blocks_512: u32,
    flags: u32,
    i_block: [u8; 60],
}

impl Ext4Inode {
    fn decode(ino: u32, raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() < 128 {
            return Err("ext4: Truncated inode");
        }
        let mode = le_u16(raw, 0);
        let uid_lo = le_u16(raw, 2) as u32;
        let size_lo = le_u32(raw, 4) as u64;
        let atime = le_u32(raw, 8);
        let ctime = le_u32(raw, 12);
        let mtime = le_u32(raw, 16);
        let gid_lo = le_u16(raw, 24) as u32;
        let links_count = le_u16(raw, 26);
        let blocks_512 = le_u32(raw, 28);
        let flags = le_u32(raw, 32);
        let mut i_block = [0u8; 60];
        i_block.copy_from_slice(&raw[40..100]);
        let size_hi = if (mode & S_IFMT) == S_IFREG {
            le_u32(raw, 108) as u64
        } else {
            0
        };
        let uid_hi = le_u16(raw, 120) as u32;
        let gid_hi = le_u16(raw, 122) as u32;
        Ok(Self {
            ino,
            mode,
            uid: uid_lo | (uid_hi << 16),
            gid: gid_lo | (gid_hi << 16),
            size: size_lo | (size_hi << 32),
            atime,
            ctime,
            mtime,
            links_count,
            blocks_512,
            flags,
            i_block,
        })
    }

    fn encode_into(&self, dst: &mut [u8]) {
        put_u16(dst, 0, self.mode);
        put_u16(dst, 2, (self.uid & 0xFFFF) as u16);
        put_u32(dst, 4, (self.size & 0xFFFF_FFFF) as u32);
        put_u32(dst, 8, self.atime);
        put_u32(dst, 12, self.ctime);
        put_u32(dst, 16, self.mtime);
        put_u16(dst, 24, (self.gid & 0xFFFF) as u16);
        put_u16(dst, 26, self.links_count);
        put_u32(dst, 28, self.blocks_512);
        put_u32(dst, 32, self.flags);
        dst[40..100].copy_from_slice(&self.i_block);
        if (self.mode & S_IFMT) == S_IFREG {
            put_u32(dst, 108, (self.size >> 32) as u32);
        }
        put_u16(dst, 120, (self.uid >> 16) as u16);
        put_u16(dst, 122, (self.gid >> 16) as u16);
    }

    fn node_kind(&self) -> VfsNodeKind {
        match self.mode & S_IFMT {
            S_IFDIR => VfsNodeKind::Directory,
            S_IFLNK => VfsNodeKind::Symlink,
            _ => VfsNodeKind::File,
        }
    }
}

/// Mounted `ext4` (and `ext2`/`ext3` compatible) filesystem volume.
pub struct Ext4Volume {
    pub dev: BlockDevice,
    pub label: String,
    pub block_size: usize,
    pub blocks_count: u64,
    pub free_blocks: u64,
    pub inodes_count: u32,
    pub free_inodes: u32,
    pub first_data_block: u32,
    pub blocks_per_group: u32,
    pub inodes_per_group: u32,
    pub inode_size: usize,
    pub desc_size: usize,
    pub feature_incompat: u32,
    #[allow(dead_code)]
    pub feature_ro_compat: u32,
    pub writable: bool,
    groups: Vec<GroupDesc>,
}

impl Ext4Volume {
    pub fn mount(dev: BlockDevice) -> Result<Self, &'static str> {
        let mut sb = [0u8; 1024];
        dev.read_bytes(1024, &mut sb)?;
        if le_u16(&sb, 56) != EXT4_MAGIC {
            return Err("ext4: Invalid superblock magic (expected 0xEF53)");
        }

        let inodes_count = le_u32(&sb, 0);
        let blocks_lo = le_u32(&sb, 4) as u64;
        let free_blocks_lo = le_u32(&sb, 12) as u64;
        let free_inodes = le_u32(&sb, 16);
        let first_data_block = le_u32(&sb, 20);
        let log_blk_sz = le_u32(&sb, 24);
        if log_blk_sz > 4 {
            return Err("ext4: Unsupported block size");
        }
        let block_size = 1024usize << log_blk_sz;
        let blocks_per_group = le_u32(&sb, 32).max(1);
        let inodes_per_group = le_u32(&sb, 40).max(1);
        let rev_level = le_u32(&sb, 76);
        let inode_size = if rev_level == 0 {
            128
        } else {
            (le_u16(&sb, 88) as usize).max(128)
        };
        let feature_incompat = le_u32(&sb, 96);
        let feature_ro_compat = le_u32(&sb, 100);
        let is_64bit = (feature_incompat & EXT4_INCOMPAT_64BIT) != 0;
        let desc_size = if is_64bit {
            (le_u16(&sb, 254) as usize).max(64)
        } else {
            32
        };

        let blocks_count = if is_64bit {
            blocks_lo | ((le_u32(&sb, 336) as u64) << 32)
        } else {
            blocks_lo
        };
        let free_blocks = if is_64bit {
            free_blocks_lo | ((le_u32(&sb, 344) as u64) << 32)
        } else {
            free_blocks_lo
        };

        let lbl_end = sb[120..136].iter().position(|&c| c == 0).unwrap_or(16);
        let lbl_str = core::str::from_utf8(&sb[120..120 + lbl_end]).unwrap_or("").trim();
        let label = if lbl_str.is_empty() {
            String::from("EXT4_VOL")
        } else {
            String::from(lbl_str)
        };

        let num_groups = blocks_count
            .saturating_sub(first_data_block as u64)
            .div_ceil(blocks_per_group as u64)
            .clamp(1, 2048) as usize;
        let bgdt_block: u64 = if block_size == 1024 { 2 } else { 1 };
        let bgdt_bytes = num_groups * desc_size;
        let mut bgdt_raw = vec![0u8; bgdt_bytes];
        dev.read_bytes(bgdt_block * (block_size as u64), &mut bgdt_raw)?;

        let mut groups = Vec::with_capacity(num_groups);
        for g in 0..num_groups {
            let d = &bgdt_raw[g * desc_size..(g + 1) * desc_size];
            let mut bb = le_u32(d, 0) as u64;
            let mut ib = le_u32(d, 4) as u64;
            let mut it = le_u32(d, 8) as u64;
            let mut fb = le_u16(d, 12) as u32;
            let mut fi = le_u16(d, 14) as u32;
            let mut ud = le_u16(d, 16) as u32;
            if desc_size >= 64 {
                bb |= (le_u32(d, 32) as u64) << 32;
                ib |= (le_u32(d, 36) as u64) << 32;
                it |= (le_u32(d, 40) as u64) << 32;
                fb |= (le_u16(d, 44) as u32) << 16;
                fi |= (le_u16(d, 46) as u32) << 16;
                ud |= (le_u16(d, 48) as u32) << 16;
            }
            groups.push(GroupDesc {
                block_bitmap: bb,
                inode_bitmap: ib,
                inode_table: it,
                free_blocks: fb,
                free_inodes: fi,
                used_dirs: ud,
            });
        }

        // Preserve checksum safety: external Linux disks with `RO_COMPAT_METADATA_CSUM` mount R/O safely.
        let writable = (feature_ro_compat & EXT4_RO_COMPAT_METADATA_CSUM) == 0;

        let vol = Self {
            dev,
            label,
            block_size,
            blocks_count,
            free_blocks,
            inodes_count,
            free_inodes,
            first_data_block,
            blocks_per_group,
            inodes_per_group,
            inode_size,
            desc_size,
            feature_incompat,
            feature_ro_compat,
            writable,
            groups,
        };
        let _ = vol.read_inode(EXT4_ROOT_INO)?;
        Ok(vol)
    }

    fn read_block(&self, blk: u64, out: &mut [u8]) -> Result<(), &'static str> {
        let off = blk
            .checked_mul(self.block_size as u64)
            .ok_or("ext4: Block offset overflow")?;
        self.dev.read_bytes(off, &mut out[..self.block_size])
    }

    fn write_block(&mut self, blk: u64, data: &[u8]) -> Result<(), &'static str> {
        let off = blk
            .checked_mul(self.block_size as u64)
            .ok_or("ext4: Block offset overflow")?;
        self.dev.write_bytes(off, &data[..self.block_size])
    }

    fn inode_byte_offset(&self, ino: u32) -> Result<u64, &'static str> {
        if ino == 0 || ino > self.inodes_count {
            return Err("ext4: Inode out of range");
        }
        let g = ((ino - 1) / self.inodes_per_group) as usize;
        let idx = ((ino - 1) % self.inodes_per_group) as u64;
        let grp = self.groups.get(g).ok_or("ext4: Group index out of range")?;
        Ok(grp.inode_table * (self.block_size as u64) + idx * (self.inode_size as u64))
    }

    fn read_inode(&self, ino: u32) -> Result<Ext4Inode, &'static str> {
        let off = self.inode_byte_offset(ino)?;
        let mut raw = vec![0u8; self.inode_size];
        self.dev.read_bytes(off, &mut raw)?;
        Ext4Inode::decode(ino, &raw)
    }

    fn write_inode(&mut self, inode: &Ext4Inode) -> Result<(), &'static str> {
        let off = self.inode_byte_offset(inode.ino)?;
        let mut raw = vec![0u8; self.inode_size];
        let _ = self.dev.read_bytes(off, &mut raw);
        inode.encode_into(&mut raw);
        self.dev.write_bytes(off, &raw)
    }

    fn collect_extents_node(
        &self,
        node: &[u8],
        out: &mut Vec<(u32, u32, u64, bool)>,
        depth_guard: u8,
    ) -> Result<(), &'static str> {
        if node.len() < 12 || depth_guard > 5 {
            return Err("ext4: Invalid extent node");
        }
        if le_u16(node, 0) != EXT4_EXT_MAGIC {
            return Err("ext4: Bad extent header magic");
        }
        let entries = le_u16(node, 2) as usize;
        let depth = le_u16(node, 6);
        if depth == 0 {
            for i in 0..entries {
                let o = 12 + i * 12;
                if o + 12 > node.len() {
                    break;
                }
                let ee_block = le_u32(node, o);
                let raw_len = le_u16(node, o + 4);
                let uninit = raw_len > 32768;
                let ee_len = if uninit {
                    (raw_len - 32768) as u32
                } else {
                    raw_len as u32
                };
                let start_hi = le_u16(node, o + 6) as u64;
                let start_lo = le_u32(node, o + 8) as u64;
                let phys = (start_hi << 32) | start_lo;
                out.push((ee_block, ee_len, phys, uninit));
            }
        } else {
            let mut child_blk = vec![0u8; self.block_size];
            for i in 0..entries {
                let o = 12 + i * 12;
                if o + 12 > node.len() {
                    break;
                }
                let leaf_lo = le_u32(node, o + 4) as u64;
                let leaf_hi = le_u16(node, o + 8) as u64;
                let child_phys = (leaf_hi << 32) | leaf_lo;
                self.read_block(child_phys, &mut child_blk)?;
                self.collect_extents_node(&child_blk, out, depth_guard + 1)?;
            }
        }
        Ok(())
    }

    fn read_inode_data(&self, inode: &Ext4Inode) -> Result<Vec<u8>, &'static str> {
        let sz = (inode.size as usize).min(MAX_EXT4_FILE_BYTES);
        if sz == 0 {
            return Ok(Vec::new());
        }
        // Fast inline symlink stored directly in `i_block[0..60]`
        if (inode.mode & S_IFMT) == S_IFLNK && inode.blocks_512 == 0 && sz <= 60 {
            return Ok(inode.i_block[..sz].to_vec());
        }

        let mut out = vec![0u8; sz];
        let mut blk_buf = vec![0u8; self.block_size];

        if (inode.flags & EXT4_EXTENTS_FL) != 0 {
            let mut exts = Vec::new();
            self.collect_extents_node(&inode.i_block, &mut exts, 0)?;
            for (log_start, count, phys_start, uninit) in exts {
                if uninit {
                    continue;
                }
                for k in 0..count {
                    let dst_off = ((log_start + k) as usize).saturating_mul(self.block_size);
                    if dst_off >= sz {
                        break;
                    }
                    self.read_block(phys_start + k as u64, &mut blk_buf)?;
                    let take = (sz - dst_off).min(self.block_size);
                    out[dst_off..dst_off + take].copy_from_slice(&blk_buf[..take]);
                }
            }
        } else {
            // Classic ext2/ext3 direct (0..11) + singly indirect (12) + doubly indirect (13)
            let mut block_ptrs: Vec<u32> = Vec::new();
            for i in 0..12 {
                block_ptrs.push(le_u32(&inode.i_block, i * 4));
            }
            let ptrs_per_blk = self.block_size / 4;
            let need_blks = sz.div_ceil(self.block_size);
            if need_blks > 12 {
                let ind = le_u32(&inode.i_block, 12 * 4);
                if ind != 0 {
                    let mut ibuf = vec![0u8; self.block_size];
                    self.read_block(ind as u64, &mut ibuf)?;
                    for i in 0..ptrs_per_blk {
                        block_ptrs.push(le_u32(&ibuf, i * 4));
                    }
                }
            }
            if need_blks > 12 + ptrs_per_blk {
                let dind = le_u32(&inode.i_block, 13 * 4);
                if dind != 0 {
                    let mut dbuf = vec![0u8; self.block_size];
                    let mut ibuf = vec![0u8; self.block_size];
                    self.read_block(dind as u64, &mut dbuf)?;
                    'd_outer: for i in 0..ptrs_per_blk {
                        let sblk = le_u32(&dbuf, i * 4);
                        if sblk == 0 {
                            continue;
                        }
                        self.read_block(sblk as u64, &mut ibuf)?;
                        for j in 0..ptrs_per_blk {
                            block_ptrs.push(le_u32(&ibuf, j * 4));
                            if block_ptrs.len() >= need_blks {
                                break 'd_outer;
                            }
                        }
                    }
                }
            }
            for (log_idx, &phys) in block_ptrs.iter().enumerate() {
                let dst_off = log_idx * self.block_size;
                if dst_off >= sz {
                    break;
                }
                if phys != 0 {
                    self.read_block(phys as u64, &mut blk_buf)?;
                    let take = (sz - dst_off).min(self.block_size);
                    out[dst_off..dst_off + take].copy_from_slice(&blk_buf[..take]);
                }
            }
        }
        Ok(out)
    }

    fn list_dir_inode(&self, dir_ino: u32) -> Result<Vec<(u32, u8, String)>, &'static str> {
        let inode = self.read_inode(dir_ino)?;
        if (inode.mode & S_IFMT) != S_IFDIR {
            return Err("ext4: Not a directory");
        }
        let data = self.read_inode_data(&inode)?;
        let mut entries = Vec::new();
        let mut pos = 0usize;
        while pos + 8 <= data.len() {
            let ino = le_u32(&data, pos);
            let rec_len = le_u16(&data, pos + 4) as usize;
            let name_len = data[pos + 6] as usize;
            let ftype = data[pos + 7];
            if rec_len < 8 || pos + rec_len > data.len() {
                break;
            }
            if ino != 0 && name_len > 0 && 8 + name_len <= rec_len {
                if let Ok(name) = core::str::from_utf8(&data[pos + 8..pos + 8 + name_len]) {
                    if name != "." && name != ".." {
                        entries.push((ino, ftype, String::from(name)));
                    }
                }
            }
            pos += rec_len;
        }
        Ok(entries)
    }

    fn resolve_path(&self, rel: &str, follow_last: bool, depth: u8) -> Result<Ext4Inode, &'static str> {
        if depth > 8 {
            return Err("ext4: Symlink loop limit exceeded");
        }
        let trimmed = rel.trim().trim_matches('/');
        if trimmed.is_empty() {
            return self.read_inode(EXT4_ROOT_INO);
        }
        let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();
        let mut cur_ino = EXT4_ROOT_INO;
        for (idx, part) in parts.iter().enumerate() {
            if *part == "." {
                continue;
            }
            let list = self.list_dir_inode(cur_ino)?;
            let Some((child_ino, _, _)) = list.into_iter().find(|(_, _, n)| n == part) else {
                return Err("ext4: Path not found");
            };
            let child = self.read_inode(child_ino)?;
            let is_last = idx + 1 == parts.len();
            if (child.mode & S_IFMT) == S_IFLNK && (!is_last || follow_last) {
                let target_b = self.read_inode_data(&child)?;
                let target = core::str::from_utf8(&target_b).map_err(|_| "ext4: Invalid symlink")?;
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
                return self.resolve_path(&rebuilt, follow_last, depth + 1);
            }
            cur_ino = child_ino;
        }
        self.read_inode(cur_ino)
    }

    // ── Write / Allocation Helpers (for writable ext4 volumes) ───────────────

    fn sync_superblock_and_groups(&mut self) -> Result<(), &'static str> {
        let mut sb = [0u8; 1024];
        self.dev.read_bytes(1024, &mut sb)?;
        put_u32(&mut sb, 12, (self.free_blocks & 0xFFFF_FFFF) as u32);
        put_u32(&mut sb, 16, self.free_inodes);
        if (self.feature_incompat & EXT4_INCOMPAT_64BIT) != 0 {
            put_u32(&mut sb, 344, (self.free_blocks >> 32) as u32);
        }
        self.dev.write_bytes(1024, &sb)?;

        let bgdt_block: u64 = if self.block_size == 1024 { 2 } else { 1 };
        let bgdt_off = bgdt_block * (self.block_size as u64);
        let mut raw = vec![0u8; self.groups.len() * self.desc_size];
        self.dev.read_bytes(bgdt_off, &mut raw)?;
        for (i, g) in self.groups.iter().enumerate() {
            let d = &mut raw[i * self.desc_size..(i + 1) * self.desc_size];
            put_u16(d, 12, (g.free_blocks & 0xFFFF) as u16);
            put_u16(d, 14, (g.free_inodes & 0xFFFF) as u16);
            put_u16(d, 16, (g.used_dirs & 0xFFFF) as u16);
            if self.desc_size >= 64 {
                put_u16(d, 44, (g.free_blocks >> 16) as u16);
                put_u16(d, 46, (g.free_inodes >> 16) as u16);
                put_u16(d, 48, (g.used_dirs >> 16) as u16);
            }
        }
        self.dev.write_bytes(bgdt_off, &raw)
    }

    fn alloc_inode(&mut self) -> Result<u32, &'static str> {
        let mut bm = vec![0u8; self.block_size];
        for g in 0..self.groups.len() {
            if self.groups[g].free_inodes == 0 {
                continue;
            }
            let bm_blk = self.groups[g].inode_bitmap;
            self.read_block(bm_blk, &mut bm)?;
            let start_bit = if g == 0 { 11usize } else { 0usize }; // Skip reserved inodes 1..11
            let max_bits = (self.inodes_per_group as usize).min(self.block_size * 8);
            for bit in start_bit..max_bits {
                if (bm[bit / 8] & (1 << (bit % 8))) == 0 {
                    bm[bit / 8] |= 1 << (bit % 8);
                    self.write_block(bm_blk, &bm)?;
                    self.groups[g].free_inodes = self.groups[g].free_inodes.saturating_sub(1);
                    self.free_inodes = self.free_inodes.saturating_sub(1);
                    return Ok((g as u32) * self.inodes_per_group + (bit as u32) + 1);
                }
            }
        }
        Err("ext4: No free inodes available")
    }

    fn free_inode(&mut self, ino: u32, was_dir: bool) -> Result<(), &'static str> {
        if ino <= 11 || ino > self.inodes_count {
            return Ok(());
        }
        let g = ((ino - 1) / self.inodes_per_group) as usize;
        let bit = ((ino - 1) % self.inodes_per_group) as usize;
        let bm_blk = self.groups[g].inode_bitmap;
        let mut bm = vec![0u8; self.block_size];
        self.read_block(bm_blk, &mut bm)?;
        if (bm[bit / 8] & (1 << (bit % 8))) != 0 {
            bm[bit / 8] &= !(1 << (bit % 8));
            self.write_block(bm_blk, &bm)?;
            self.groups[g].free_inodes = self.groups[g].free_inodes.saturating_add(1);
            if was_dir {
                self.groups[g].used_dirs = self.groups[g].used_dirs.saturating_sub(1);
            }
            self.free_inodes = self.free_inodes.saturating_add(1);
        }
        Ok(())
    }

    fn alloc_blocks(&mut self, count: u32) -> Result<Vec<(u32, u32, u64)>, &'static str> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut out: Vec<(u32, u32, u64)> = Vec::new();
        let mut rem = count;
        let mut log = 0u32;
        let mut bm = vec![0u8; self.block_size];

        for g in 0..self.groups.len() {
            if rem == 0 {
                break;
            }
            if self.groups[g].free_blocks == 0 {
                continue;
            }
            let bm_blk = self.groups[g].block_bitmap;
            self.read_block(bm_blk, &mut bm)?;
            let grp_base = (self.first_data_block as u64) + (g as u64) * (self.blocks_per_group as u64);
            let max_bits = (self.blocks_per_group as usize)
                .min(self.block_size * 8)
                .min(self.blocks_count.saturating_sub(grp_base) as usize);

            let mut dirty = false;
            let mut b = 0usize;
            while b < max_bits && rem > 0 {
                if (bm[b / 8] & (1 << (b % 8))) == 0 {
                    let run_start = b;
                    let mut run_len = 0u32;
                    while b < max_bits && rem > 0 && (bm[b / 8] & (1 << (b % 8))) == 0 {
                        bm[b / 8] |= 1 << (b % 8);
                        b += 1;
                        run_len += 1;
                        rem -= 1;
                        dirty = true;
                    }
                    out.push((log, run_len, grp_base + run_start as u64));
                    log += run_len;
                    self.groups[g].free_blocks = self.groups[g].free_blocks.saturating_sub(run_len);
                    self.free_blocks = self.free_blocks.saturating_sub(run_len as u64);
                } else {
                    b += 1;
                }
            }
            if dirty {
                self.write_block(bm_blk, &bm)?;
            }
        }
        if rem > 0 {
            return Err("ext4: Disk full");
        }
        Ok(out)
    }

    fn free_inode_extents(&mut self, inode: &Ext4Inode) -> Result<(), &'static str> {
        if (inode.flags & EXT4_EXTENTS_FL) == 0 {
            return Ok(());
        }
        let mut exts = Vec::new();
        self.collect_extents_node(&inode.i_block, &mut exts, 0)?;
        let mut bm = vec![0u8; self.block_size];
        for (_, count, phys_start, _) in exts {
            for k in 0..count as u64 {
                let blk = phys_start + k;
                if blk < self.first_data_block as u64 {
                    continue;
                }
                let rel = blk - self.first_data_block as u64;
                let g = (rel / (self.blocks_per_group as u64)) as usize;
                let bit = (rel % (self.blocks_per_group as u64)) as usize;
                if let Some(grp) = self.groups.get_mut(g) {
                    let bm_blk = grp.block_bitmap;
                    self.read_block(bm_blk, &mut bm)?;
                    if (bm[bit / 8] & (1 << (bit % 8))) != 0 {
                        bm[bit / 8] &= !(1 << (bit % 8));
                        self.write_block(bm_blk, &bm)?;
                        self.groups[g].free_blocks = self.groups[g].free_blocks.saturating_add(1);
                        self.free_blocks = self.free_blocks.saturating_add(1);
                    }
                }
            }
        }
        Ok(())
    }

    fn encode_inline_extents(i_block: &mut [u8; 60], exts: &[(u32, u32, u64)]) -> Result<(), &'static str> {
        if exts.len() > 4 {
            return Err("ext4: File exceeds 4 direct leaf extents");
        }
        *i_block = [0u8; 60];
        put_u16(i_block, 0, EXT4_EXT_MAGIC);
        put_u16(i_block, 2, exts.len() as u16);
        put_u16(i_block, 4, 4); // eh_max = 4 inside 60-byte i_block
        put_u16(i_block, 6, 0); // depth = 0
        for (i, &(log, cnt, phys)) in exts.iter().enumerate() {
            let o = 12 + i * 12;
            put_u32(i_block, o, log);
            put_u16(i_block, o + 4, cnt as u16);
            put_u16(i_block, o + 6, ((phys >> 32) & 0xFFFF) as u16);
            put_u32(i_block, o + 8, (phys & 0xFFFF_FFFF) as u32);
        }
        Ok(())
    }

    fn dir_add_entry(
        &mut self,
        parent: &mut Ext4Inode,
        child_ino: u32,
        ftype: u8,
        name: &str,
    ) -> Result<(), &'static str> {
        let nb = name.as_bytes();
        if nb.is_empty() || nb.len() > 255 {
            return Err("ext4: Invalid filename");
        }
        let need_len = (8 + nb.len() + 3) & !3;
        let mut exts = Vec::new();
        if (parent.flags & EXT4_EXTENTS_FL) != 0 {
            self.collect_extents_node(&parent.i_block, &mut exts, 0)?;
        } else {
            return Err("ext4: Directory write requires extent-enabled directory");
        }

        let mut blk = vec![0u8; self.block_size];
        for &(_, count, phys_start, _) in &exts {
            for k in 0..count {
                let pblk = phys_start + k as u64;
                self.read_block(pblk, &mut blk)?;
                let mut pos = 0usize;
                while pos + 8 <= self.block_size {
                    let ino = le_u32(&blk, pos);
                    let rec_len = le_u16(&blk, pos + 4) as usize;
                    let nlen = blk[pos + 6] as usize;
                    if rec_len < 8 || pos + rec_len > self.block_size {
                        break;
                    }
                    if ino == 0 && rec_len >= need_len {
                        put_u32(&mut blk, pos, child_ino);
                        blk[pos + 6] = nb.len() as u8;
                        blk[pos + 7] = ftype;
                        blk[pos + 8..pos + 8 + nb.len()].copy_from_slice(nb);
                        self.write_block(pblk, &blk)?;
                        return Ok(());
                    }
                    let actual = (8 + nlen + 3) & !3;
                    let slack = rec_len.saturating_sub(actual);
                    if ino != 0 && slack >= need_len {
                        put_u16(&mut blk, pos + 4, actual as u16);
                        let npos = pos + actual;
                        put_u32(&mut blk, npos, child_ino);
                        put_u16(&mut blk, npos + 4, slack as u16);
                        blk[npos + 6] = nb.len() as u8;
                        blk[npos + 7] = ftype;
                        blk[npos + 8..npos + 8 + nb.len()].copy_from_slice(nb);
                        self.write_block(pblk, &blk)?;
                        return Ok(());
                    }
                    pos += rec_len;
                }
            }
        }
        Err("ext4: Directory block full")
    }

    fn dir_remove_entry(&mut self, parent: &Ext4Inode, name: &str) -> Result<(), &'static str> {
        let mut exts = Vec::new();
        if (parent.flags & EXT4_EXTENTS_FL) != 0 {
            self.collect_extents_node(&parent.i_block, &mut exts, 0)?;
        } else {
            return Err("ext4: Directory remove requires extent directory");
        }
        let mut blk = vec![0u8; self.block_size];
        for &(_, count, phys_start, _) in &exts {
            for k in 0..count {
                let pblk = phys_start + k as u64;
                self.read_block(pblk, &mut blk)?;
                let mut pos = 0usize;
                let mut prev_pos: Option<usize> = None;
                while pos + 8 <= self.block_size {
                    let ino = le_u32(&blk, pos);
                    let rec_len = le_u16(&blk, pos + 4) as usize;
                    let nlen = blk[pos + 6] as usize;
                    if rec_len < 8 || pos + rec_len > self.block_size {
                        break;
                    }
                    if ino != 0 && 8 + nlen <= rec_len {
                        if let Ok(en) = core::str::from_utf8(&blk[pos + 8..pos + 8 + nlen]) {
                            if en == name {
                                if let Some(pp) = prev_pos {
                                    let prev_len = le_u16(&blk, pp + 4) as usize;
                                    put_u16(&mut blk, pp + 4, (prev_len + rec_len) as u16);
                                } else {
                                    put_u32(&mut blk, pos, 0);
                                }
                                self.write_block(pblk, &blk)?;
                                return Ok(());
                            }
                        }
                    }
                    prev_pos = Some(pos);
                    pos += rec_len;
                }
            }
        }
        Err("ext4: Entry not found")
    }

    // ── Public VFS Interface ─────────────────────────────────────────────────

    pub fn list_dir(&self, rel: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
        let dir = self.resolve_path(rel, true, 0)?;
        let entries = self.list_dir_inode(dir.ino)?;
        let mut out = Vec::with_capacity(entries.len());
        for (ino, _, name) in entries {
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

    pub fn read_file(&self, rel: &str) -> Result<Vec<u8>, &'static str> {
        let ino = self.resolve_path(rel, true, 0)?;
        if (ino.mode & S_IFMT) == S_IFDIR {
            return Err("ext4: Cannot read directory as file");
        }
        self.read_inode_data(&ino)
    }

    pub fn stat(&self, rel: &str, follow_symlink: bool) -> Result<VfsMetadata, &'static str> {
        let ino = self.resolve_path(rel, follow_symlink, 0)?;
        let symlink_target = if (ino.mode & S_IFMT) == S_IFLNK {
            self.read_inode_data(&ino)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
        } else {
            None
        };
        Ok(VfsMetadata {
            kind: ino.node_kind(),
            size: ino.size,
            mode: ino.mode & 0o777,
            uid: ino.uid,
            gid: ino.gid,
            inode: ino.ino as u64,
            mtime_utc: ino.mtime as i64,
            fs_kind: FsKind::Ext4,
            symlink_target,
        })
    }

    pub fn write_file(
        &mut self,
        rel: &str,
        data: &[u8],
        uid: u32,
        gid: u32,
    ) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only (metadata_csum active)");
        }
        if data.len() > MAX_EXT4_FILE_BYTES {
            return Err("ext4: File exceeds 32 MiB limit");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let mut parent = self.resolve_path(parent_rel, true, 0)?;
        if (parent.mode & S_IFMT) != S_IFDIR {
            return Err("ext4: Parent is not a directory");
        }
        let existing = self
            .list_dir_inode(parent.ino)?
            .into_iter()
            .find(|(_, _, n)| n == leaf)
            .map(|(i, _, _)| i);

        let now = rtc::now_utc_epoch_secs().max(0) as u32;
        let (mut inode, is_new) = if let Some(ino) = existing {
            let mut old = self.read_inode(ino)?;
            if (old.mode & S_IFMT) == S_IFDIR {
                return Err("ext4: Cannot overwrite directory");
            }
            self.free_inode_extents(&old)?;
            old.mtime = now;
            old.atime = now;
            (old, false)
        } else {
            let ino = self.alloc_inode()?;
            let fresh = Ext4Inode {
                ino,
                mode: S_IFREG | 0o644,
                uid,
                gid,
                size: 0,
                atime: now,
                ctime: now,
                mtime: now,
                links_count: 1,
                blocks_512: 0,
                flags: EXT4_EXTENTS_FL,
                i_block: [0u8; 60],
            };
            (fresh, true)
        };

        let need_blks = if data.is_empty() {
            0
        } else {
            data.len().div_ceil(self.block_size) as u32
        };
        let exts = self.alloc_blocks(need_blks)?;
        let mut blk = vec![0u8; self.block_size];
        let mut off = 0usize;
        for &(_, cnt, phys_start) in &exts {
            for k in 0..cnt {
                blk.fill(0);
                let take = (data.len() - off).min(self.block_size);
                blk[..take].copy_from_slice(&data[off..off + take]);
                self.write_block(phys_start + k as u64, &blk)?;
                off += take;
            }
        }
        inode.flags = EXT4_EXTENTS_FL;
        inode.size = data.len() as u64;
        inode.blocks_512 = need_blks * ((self.block_size / 512) as u32);
        Self::encode_inline_extents(&mut inode.i_block, &exts)?;
        self.write_inode(&inode)?;

        if is_new {
            self.dir_add_entry(&mut parent, inode.ino, FT_REG_FILE, leaf)?;
            parent.mtime = now;
            self.write_inode(&parent)?;
        }
        self.sync_superblock_and_groups()?;
        self.dev.flush()
    }

    pub fn create_dir(&mut self, rel: &str, uid: u32, gid: u32) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let mut parent = self.resolve_path(parent_rel, true, 0)?;
        if self.list_dir_inode(parent.ino)?.iter().any(|(_, _, n)| n == leaf) {
            return Ok(());
        }

        let now = rtc::now_utc_epoch_secs().max(0) as u32;
        let ino = self.alloc_inode()?;
        let exts = self.alloc_blocks(1)?;
        let dir_blk_phys = exts[0].2;

        // Build `.` and `..` directory entries inside the new block
        let mut blk = vec![0u8; self.block_size];
        put_u32(&mut blk, 0, ino);
        put_u16(&mut blk, 4, 12);
        blk[6] = 1;
        blk[7] = FT_DIR;
        blk[8] = b'.';

        put_u32(&mut blk, 12, parent.ino);
        put_u16(&mut blk, 16, (self.block_size - 12) as u16);
        blk[18] = 2;
        blk[19] = FT_DIR;
        blk[20] = b'.';
        blk[21] = b'.';
        self.write_block(dir_blk_phys, &blk)?;

        let mut dir_inode = Ext4Inode {
            ino,
            mode: S_IFDIR | 0o755,
            uid,
            gid,
            size: self.block_size as u64,
            atime: now,
            ctime: now,
            mtime: now,
            links_count: 2,
            blocks_512: (self.block_size / 512) as u32,
            flags: EXT4_EXTENTS_FL,
            i_block: [0u8; 60],
        };
        Self::encode_inline_extents(&mut dir_inode.i_block, &exts)?;
        self.write_inode(&dir_inode)?;

        let g = ((ino - 1) / self.inodes_per_group) as usize;
        if let Some(grp) = self.groups.get_mut(g) {
            grp.used_dirs = grp.used_dirs.saturating_add(1);
        }

        self.dir_add_entry(&mut parent, ino, FT_DIR, leaf)?;
        parent.links_count = parent.links_count.saturating_add(1);
        parent.mtime = now;
        self.write_inode(&parent)?;
        self.sync_superblock_and_groups()?;
        self.dev.flush()
    }

    pub fn create_symlink(
        &mut self,
        link_rel: &str,
        target: &str,
        uid: u32,
        gid: u32,
    ) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only");
        }
        let tb = target.as_bytes();
        if tb.is_empty() || tb.len() > 60 {
            return Err("ext4: Fast symlink target must be 1..=60 bytes");
        }
        let trimmed = link_rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let mut parent = self.resolve_path(parent_rel, true, 0)?;
        let now = rtc::now_utc_epoch_secs().max(0) as u32;
        let ino = self.alloc_inode()?;
        let mut ib = [0u8; 60];
        ib[..tb.len()].copy_from_slice(tb);

        let sym = Ext4Inode {
            ino,
            mode: S_IFLNK | 0o777,
            uid,
            gid,
            size: tb.len() as u64,
            atime: now,
            ctime: now,
            mtime: now,
            links_count: 1,
            blocks_512: 0,
            flags: 0,
            i_block: ib,
        };
        self.write_inode(&sym)?;
        self.dir_add_entry(&mut parent, ino, FT_SYMLINK, leaf)?;
        parent.mtime = now;
        self.write_inode(&parent)?;
        self.sync_superblock_and_groups()?;
        self.dev.flush()
    }

    pub fn remove(&mut self, rel: &str) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only");
        }
        let trimmed = rel.trim().trim_matches('/');
        let (parent_rel, leaf) = if let Some(p) = trimmed.rfind('/') {
            (&trimmed[..p], &trimmed[p + 1..])
        } else {
            ("", trimmed)
        };
        let mut parent = self.resolve_path(parent_rel, true, 0)?;
        let target = self.resolve_path(trimmed, false, 0)?;
        let is_dir = (target.mode & S_IFMT) == S_IFDIR;
        if is_dir && !self.list_dir_inode(target.ino)?.is_empty() {
            return Err("ext4: Directory not empty");
        }
        self.dir_remove_entry(&parent, leaf)?;
        self.free_inode_extents(&target)?;
        self.free_inode(target.ino, is_dir)?;
        if is_dir {
            parent.links_count = parent.links_count.saturating_sub(1);
            self.write_inode(&parent)?;
        }
        self.sync_superblock_and_groups()?;
        self.dev.flush()
    }

    pub fn chmod(&mut self, rel: &str, mode: u16) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only");
        }
        let mut ino = self.resolve_path(rel, true, 0)?;
        ino.mode = (ino.mode & S_IFMT) | (mode & 0o777);
        ino.ctime = rtc::now_utc_epoch_secs().max(0) as u32;
        self.write_inode(&ino)?;
        self.dev.flush()
    }

    pub fn chown(&mut self, rel: &str, uid: u32, gid: u32) -> Result<(), &'static str> {
        if !self.writable {
            return Err("ext4: Volume mounted read-only");
        }
        let mut ino = self.resolve_path(rel, true, 0)?;
        ino.uid = uid;
        ino.gid = gid;
        ino.ctime = rtc::now_utc_epoch_secs().max(0) as u32;
        self.write_inode(&ino)?;
        self.dev.flush()
    }

    pub fn sync(&mut self) -> Result<(), &'static str> {
        if self.writable {
            self.sync_superblock_and_groups()?;
        }
        self.dev.flush()
    }

    pub fn capacity_bytes(&self) -> (u64, u64) {
        let total = self.blocks_count * (self.block_size as u64);
        let free = self.free_blocks * (self.block_size as u64);
        (total, free)
    }

    pub fn volume_label(&self) -> &str {
        &self.label
    }

    pub fn summary_line(&self) -> String {
        let total_kib = (self.blocks_count * (self.block_size as u64)) / 1024;
        let free_kib = (self.free_blocks * (self.block_size as u64)) / 1024;
        format!(
            "ext4 '{}' | {} KiB total ({} KiB free) | blk={}B | {}",
            self.label,
            total_kib,
            free_kib,
            self.block_size,
            if self.writable { "R/W" } else { "R/O" }
        )
    }
}
