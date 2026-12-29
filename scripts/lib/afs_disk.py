"""Artan OS Hybrid UEFI ESP + Native AFS (`ARTANFS1`) Disk Image Builder.

Builds a 128 MiB 2-partition MBR disk image (`build/artan-disk.img`):
  - Partition 1 (0xEF, 20 MiB, LBA 2048..43007): FAT16 UEFI ESP (`ARTAN_EFI`)
    containing ONLY UEFI boot payloads (`EFI/BOOT/BOOTX64.EFI`, `Boot/kernel.elf`,
    `Boot/boot.cfg`).
  - Partition 2 (0x83, 107 MiB, LBA 43008..262143): Native Journaled AFS
    (`ARTAN_OS`) holding the complete Artan OS root filesystem (`/Boot`, `/Artan`,
    `/Data`, `/System`).

Also extracts preserved user/data subtrees from an existing AFS disk image
(or seamlessly migrates them from a legacy FAT16 disk image via ``fat_disk``).
"""

from __future__ import annotations

import math
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import time
import uuid
import zlib
from typing import Dict, Iterable, List, Optional, Sequence, Tuple, Union

try:
    from . import fat_disk
except ImportError:
    import fat_disk  # type: ignore

SECTOR_SIZE = 512
TOTAL_IMAGE_SECTORS = 524288  # 256 MiB

# Partition 1: 60 MiB FAT16 UEFI EFI System Partition (1 MiB aligned, fits debug kernel.elf cleanly)
EFI_START_LBA = 2048
EFI_SECTORS = 122880  # 60 MiB (~30,647 clusters; canonical FAT16 within 128-sector FAT)

# Partition 2: 131 MiB Native AFS Root Partition (4 KiB aligned)
AFS_START_LBA = EFI_START_LBA + EFI_SECTORS  # 124928 (61 MiB, 4 KiB aligned)
AFS_SECTORS = 268288  # 131 MiB = 33,536 4 KiB blocks

# Partition 3: 64 MiB Hidden Native AFS Recovery Partition (MBR type 0x27, 4 KiB aligned)
RECOVERY_START_LBA = AFS_START_LBA + AFS_SECTORS  # 393216 (192 MiB, 4 KiB aligned)
RECOVERY_SECTORS = TOTAL_IMAGE_SECTORS - RECOVERY_START_LBA  # 131072 sectors (64 MiB = 16,384 4 KiB blocks)
RECOVERY_PART_TYPE = 0x27
RECOVERY_LABEL = "ARTAN_RECOVERY"

AFS_BLOCK_SIZE = 4096
AFS_MAGIC = b"ARTANFS1"
AFS_JOURNAL_MAGIC = b"AFSJRNL1"
AFS_VERSION = 1
AFS_INODE_SIZE = 256
AFS_INODES_PER_BLOCK = AFS_BLOCK_SIZE // AFS_INODE_SIZE  # 16
AFS_DEFAULT_JOURNAL_BLOCKS = 16
AFS_INLINE_CAP = 128
AFS_FLAG_CLEAN = 1 << 0

JOURNAL_STATE_EMPTY = 0
JOURNAL_STATE_COMMITTED = 2

INODE_KIND_FREE = 0
INODE_KIND_FILE = 1
INODE_KIND_DIR = 2
INODE_KIND_SYMLINK = 3

INODE_FLAG_INLINE = 1 << 0

PathLike = Union[str, Path]


def _crc32(data: bytes | bytearray | memoryview) -> int:
    return zlib.crc32(data) & 0xFFFFFFFF


def _write_mbr_partition_entry(
    mbr: bytearray,
    slot: int,
    bootable: int,
    part_type: int,
    start_lba: int,
    sector_count: int,
) -> None:
    off = 0x1BE + slot * 16
    mbr[off] = bootable & 0xFF
    mbr[off + 1] = 0xFE
    mbr[off + 2] = 0xFF
    mbr[off + 3] = 0xFF
    mbr[off + 4] = part_type & 0xFF
    mbr[off + 5] = 0xFE
    mbr[off + 6] = 0xFF
    mbr[off + 7] = 0xFF
    struct.pack_into("<II", mbr, off + 8, start_lba, sector_count)


def _encode_superblock(
    total_blocks: int,
    journal_start: int,
    journal_blocks: int,
    bitmap_blocks: int,
    bitmap_start: int,
    inode_table_start: int,
    inode_count: int,
    root_inode: int,
    data_start: int,
    free_blocks: int,
    free_inodes: int,
    flags: int,
    journal_seq: int,
    vol_uuid: bytes,
    created_utc: int,
    label: str,
    mounted_utc: int,
) -> bytearray:
    blk = bytearray(AFS_BLOCK_SIZE)
    blk[0:8] = AFS_MAGIC
    struct.pack_into("<II", blk, 8, AFS_VERSION, AFS_BLOCK_SIZE)
    struct.pack_into("<QQ", blk, 16, total_blocks, journal_start)
    struct.pack_into("<II", blk, 32, journal_blocks, bitmap_blocks)
    struct.pack_into("<QQ", blk, 40, bitmap_start, inode_table_start)
    struct.pack_into("<II", blk, 56, inode_count, root_inode)
    struct.pack_into("<QQ", blk, 64, data_start, free_blocks)
    struct.pack_into("<II", blk, 80, free_inodes, flags)
    struct.pack_into("<Q", blk, 88, journal_seq)
    blk[96:112] = vol_uuid[:16]
    struct.pack_into("<q", blk, 112, created_utc)
    lbl = label.encode("utf-8")[:31]
    blk[120 : 120 + len(lbl)] = lbl
    struct.pack_into("<q", blk, 152, mounted_utc)
    crc = _crc32(memoryview(blk)[:160])
    struct.pack_into("<I", blk, 160, crc)
    return blk


def _encode_inode(
    inode_no: int,
    kind: int,
    mode: int,
    uid: int,
    gid: int,
    links_count: int,
    flags: int,
    size: int,
    ctime_utc: int,
    mtime_utc: int,
    atime_utc: int,
    indirect_extent_block: int,
    payload: bytes | bytearray,
) -> bytearray:
    raw = bytearray(AFS_INODE_SIZE)
    struct.pack_into(
        "<IHHIIIIQqqqQ",
        raw,
        0,
        inode_no,
        kind,
        mode,
        uid,
        gid,
        links_count,
        flags,
        size,
        ctime_utc,
        mtime_utc,
        atime_utc,
        indirect_extent_block,
    )
    raw[64 : 64 + min(128, len(payload))] = payload[:128]
    crc = _crc32(memoryview(raw)[:252])
    struct.pack_into("<I", raw, 252, crc)
    return raw


def _pack_direct_extents(extents: Sequence[Tuple[int, int, int]]) -> bytearray:
    buf = bytearray(128)
    for idx, (logical_blk, blk_cnt, phys_blk) in enumerate(extents[:8]):
        struct.pack_into("<IIQ", buf, idx * 16, logical_blk, blk_cnt, phys_blk)
    return buf


def _pack_directory_blocks(entries: Sequence[Tuple[int, int, str]]) -> bytearray:
    """Packs `(inode_no, kind, name)` into 4 KiB AFS directory blocks (8-byte aligned records)."""
    blocks: List[bytearray] = []
    cur = bytearray(AFS_BLOCK_SIZE)
    pos = 0
    last_entry_pos = -1

    for ino, kind, name in entries:
        nb = name.encode("utf-8")
        if not nb or len(nb) > 255:
            continue
        rec_len = (8 + len(nb) + 7) & ~7
        if pos + rec_len > AFS_BLOCK_SIZE:
            if last_entry_pos >= 0:
                struct.pack_into("<H", cur, last_entry_pos + 4, AFS_BLOCK_SIZE - last_entry_pos)
            else:
                struct.pack_into("<IH", cur, 0, 0, AFS_BLOCK_SIZE)
            blocks.append(cur)
            cur = bytearray(AFS_BLOCK_SIZE)
            pos = 0
            last_entry_pos = -1

        struct.pack_into("<IHBB", cur, pos, ino, rec_len, len(nb), kind)
        cur[pos + 8 : pos + 8 + len(nb)] = nb
        last_entry_pos = pos
        pos += rec_len

    if last_entry_pos >= 0:
        struct.pack_into("<H", cur, last_entry_pos + 4, AFS_BLOCK_SIZE - last_entry_pos)
    else:
        struct.pack_into("<IH", cur, 0, 0, AFS_BLOCK_SIZE)
    blocks.append(cur)

    out = bytearray()
    for b in blocks:
        out.extend(b)
    return out


def _posix_mode_for_rel(rel_posix: str, is_dir: bool) -> Tuple[int, int, int]:
    """Returns `(mode, uid, gid)` so system dirs are protected while user/app dirs remain writable."""
    low = rel_posix.lower().strip("/")
    # Shared writable runtime areas and standard user home directories must allow non-admin writes
    if (
        low == "artan/users/guest"
        or low.startswith("artan/users/guest/")
        or low == "data/apps"
        or low.startswith("data/apps/")
        or low == "data/logs"
        or low.startswith("data/logs/")
        or low == "data/temp"
        or low.startswith("data/temp/")
    ):
        return (0o777 if is_dir else 0o666), 0, 0
    return (0o755 if is_dir else 0o644), 0, 0


def build_raw_afs_partition(
    source_dir: PathLike,
    sector_count: int = AFS_SECTORS,
    label: str = "ARTAN_OS",
    skip_efi: bool = True,
) -> bytearray:
    """Formats a raw AFS partition and populates it from ``source_dir``."""
    src = Path(source_dir)
    part_bytes = sector_count * SECTOR_SIZE
    total_blocks = part_bytes // AFS_BLOCK_SIZE
    if total_blocks < 64:
        raise RuntimeError("AFS partition too small")

    journal_start = 1
    journal_blocks = AFS_DEFAULT_JOURNAL_BLOCKS
    bitmap_start = journal_start + journal_blocks
    bits_per_blk = AFS_BLOCK_SIZE * 8
    bitmap_blocks = max(1, math.ceil(total_blocks / bits_per_blk))
    inode_table_start = bitmap_start + bitmap_blocks

    desired_inodes = max(64, min(16384, total_blocks // 4))
    inode_blocks = math.ceil(desired_inodes / AFS_INODES_PER_BLOCK)
    inode_count = inode_blocks * AFS_INODES_PER_BLOCK
    data_start = inode_table_start + inode_blocks
    usable_end = total_blocks - 1  # Last block reserved for backup superblock

    part = bytearray(part_bytes)
    bm = bytearray(bitmap_blocks * AFS_BLOCK_SIZE)

    def mark_block(blk: int) -> None:
        bm[blk >> 3] |= 1 << (blk & 7)

    for b in range(0, data_start):
        mark_block(b)
    mark_block(total_blocks - 1)

    next_data_blk = data_start
    next_inode_no = 2  # Inode 0 reserved, Inode 1 = root '/'
    now_utc = int(time.time())

    def alloc_contiguous(num_blocks: int) -> int:
        nonlocal next_data_blk
        if num_blocks <= 0:
            return 0
        if next_data_blk + num_blocks > usable_end:
            raise RuntimeError(
                f"AFS partition out of space (needed {num_blocks} blocks at {next_data_blk}/{usable_end})"
            )
        start = next_data_blk
        for b in range(start, start + num_blocks):
            mark_block(b)
        next_data_blk += num_blocks
        return start

    def write_inode_slot(ino: int, encoded: bytes | bytearray) -> None:
        blk_off = ino // AFS_INODES_PER_BLOCK
        slot = ino % AFS_INODES_PER_BLOCK
        byte_off = (inode_table_start + blk_off) * AFS_BLOCK_SIZE + slot * AFS_INODE_SIZE
        part[byte_off : byte_off + AFS_INODE_SIZE] = encoded

    def build_dir_recursive(host_dir: Path, rel_posix: str, dir_ino: int) -> None:
        nonlocal next_inode_no
        entries: List[Tuple[int, int, str]] = []
        child_dir_count = 0

        children = sorted(host_dir.iterdir(), key=lambda p: p.name.lower())
        for child in children:
            name = child.name
            # UEFI ESP files (`EFI/` and `Boot/kernel.elf`) live on Partition 1 (0xEF FAT16)
            if skip_efi:
                if not rel_posix and name.upper() == "EFI":
                    continue
                if rel_posix.lower() == "boot" and name.lower() == "kernel.elf":
                    continue
            child_rel = f"{rel_posix}/{name}" if rel_posix else name
            st = child.stat()
            mtime = int(st.st_mtime) if st.st_mtime > 0 else now_utc

            if child.is_dir():
                if next_inode_no >= inode_count:
                    raise RuntimeError("AFS partition out of inodes")
                c_ino = next_inode_no
                next_inode_no += 1
                child_dir_count += 1
                build_dir_recursive(child, child_rel, c_ino)
                entries.append((c_ino, INODE_KIND_DIR, name))
            elif child.is_file():
                if next_inode_no >= inode_count:
                    raise RuntimeError("AFS partition out of inodes")
                c_ino = next_inode_no
                next_inode_no += 1
                data = child.read_bytes()
                mode, uid, gid = _posix_mode_for_rel(child_rel, is_dir=False)
                if len(data) <= AFS_INLINE_CAP:
                    flags = INODE_FLAG_INLINE
                    payload = bytearray(128)
                    payload[: len(data)] = data
                else:
                    flags = 0
                    num_blks = math.ceil(len(data) / AFS_BLOCK_SIZE)
                    phys = alloc_contiguous(num_blks)
                    dst_off = phys * AFS_BLOCK_SIZE
                    part[dst_off : dst_off + len(data)] = data
                    payload = _pack_direct_extents([(0, num_blks, phys)])
                enc = _encode_inode(
                    inode_no=c_ino,
                    kind=INODE_KIND_FILE,
                    mode=mode,
                    uid=uid,
                    gid=gid,
                    links_count=1,
                    flags=flags,
                    size=len(data),
                    ctime_utc=mtime,
                    mtime_utc=mtime,
                    atime_utc=mtime,
                    indirect_extent_block=0,
                    payload=payload,
                )
                write_inode_slot(c_ino, enc)
                entries.append((c_ino, INODE_KIND_FILE, name))

        dir_bytes = _pack_directory_blocks(entries)
        dir_blks = len(dir_bytes) // AFS_BLOCK_SIZE
        phys = alloc_contiguous(dir_blks)
        dst_off = phys * AFS_BLOCK_SIZE
        part[dst_off : dst_off + len(dir_bytes)] = dir_bytes

        mode, uid, gid = _posix_mode_for_rel(rel_posix, is_dir=True)
        enc_dir = _encode_inode(
            inode_no=dir_ino,
            kind=INODE_KIND_DIR,
            mode=mode,
            uid=uid,
            gid=gid,
            links_count=2 + child_dir_count,
            flags=0,
            size=len(dir_bytes),
            ctime_utc=now_utc,
            mtime_utc=now_utc,
            atime_utc=now_utc,
            indirect_extent_block=0,
            payload=_pack_direct_extents([(0, dir_blks, phys)]),
        )
        write_inode_slot(dir_ino, enc_dir)

    build_dir_recursive(src, "", 1)

    # Write empty WAL journal header at `journal_start`
    jhdr = bytearray(AFS_BLOCK_SIZE)
    jhdr[0:8] = AFS_JOURNAL_MAGIC
    struct.pack_into("<QII", jhdr, 8, 1, JOURNAL_STATE_EMPTY, 0)
    struct.pack_into("<I", jhdr, 148, _crc32(memoryview(jhdr)[:148]))
    part[journal_start * AFS_BLOCK_SIZE : (journal_start + 1) * AFS_BLOCK_SIZE] = jhdr

    # Write block allocation bitmap
    bm_off = bitmap_start * AFS_BLOCK_SIZE
    part[bm_off : bm_off + len(bm)] = bm

    free_blocks = max(0, usable_end - next_data_blk)
    free_inodes = max(0, inode_count - next_inode_no)
    vol_uuid = uuid.uuid4().bytes

    sb = _encode_superblock(
        total_blocks=total_blocks,
        journal_start=journal_start,
        journal_blocks=journal_blocks,
        bitmap_blocks=bitmap_blocks,
        bitmap_start=bitmap_start,
        inode_table_start=inode_table_start,
        inode_count=inode_count,
        root_inode=1,
        data_start=data_start,
        free_blocks=free_blocks,
        free_inodes=free_inodes,
        flags=AFS_FLAG_CLEAN,
        journal_seq=1,
        vol_uuid=vol_uuid,
        created_utc=now_utc,
        label=label,
        mounted_utc=now_utc,
    )
    # Primary superblock at block 0 and backup superblock at last block
    part[0:AFS_BLOCK_SIZE] = sb
    bkp_off = (total_blocks - 1) * AFS_BLOCK_SIZE
    part[bkp_off : bkp_off + AFS_BLOCK_SIZE] = sb
    return part


def stage_factory_recovery_dir(
    clean_root_dir: PathLike,
    recovery_stage_dir: PathLike,
    version: str = "1.0.0.2701",
) -> Tuple[int, int]:
    """Stages the clean factory image (`factory/`), `snapshots/`, and `updates/` for `ARTAN_RECOVERY`."""
    src_root = Path(clean_root_dir)
    dst_root = Path(recovery_stage_dir)
    if dst_root.exists():
        shutil.rmtree(dst_root)
    factory_dir = dst_root / "factory"
    (factory_dir / "Data" / "System").mkdir(parents=True, exist_ok=True)
    (factory_dir / "Data" / "Apps").mkdir(parents=True, exist_ok=True)
    (factory_dir / "Data" / "Artan").mkdir(parents=True, exist_ok=True)
    (factory_dir / "Boot").mkdir(parents=True, exist_ok=True)
    (dst_root / "snapshots").mkdir(parents=True, exist_ok=True)
    (dst_root / "updates").mkdir(parents=True, exist_ok=True)

    file_count = 0
    total_bytes = 0

    def _copy_tree(src_sub: Path, dst_sub: Path, skip_logs: bool = False) -> None:
        nonlocal file_count, total_bytes
        if not src_sub.is_dir():
            return
        dst_sub.mkdir(parents=True, exist_ok=True)
        for item in sorted(src_sub.iterdir(), key=lambda p: p.name.lower()):
            if skip_logs and item.name.lower() in ("logs", "temp"):
                continue
            tgt = dst_sub / item.name
            if item.is_dir():
                _copy_tree(item, tgt, skip_logs=False)
            elif item.is_file():
                tgt.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(item, tgt)
                file_count += 1
                total_bytes += item.stat().st_size

    _copy_tree(src_root / "System", factory_dir / "System", skip_logs=True)
    _copy_tree(src_root / "Artan", factory_dir / "Artan", skip_logs=False)
    _copy_tree(src_root / "Data", factory_dir / "Data", skip_logs=True)

    boot_cfg = src_root / "Boot" / "boot.cfg"
    if boot_cfg.is_file():
        shutil.copy2(boot_cfg, factory_dir / "Boot" / "boot.cfg")
        file_count += 1
        total_bytes += boot_cfg.stat().st_size

    manifest = (
        f"# Artan OS Factory Recovery Manifest\n"
        f"version={version}\n"
        f"created_utc={int(time.time())}\n"
        f"files={file_count}\n"
        f"bytes={total_bytes}\n"
    )
    (factory_dir / "manifest.cfg").write_bytes(manifest.encode("utf-8"))
    return file_count, total_bytes


def build_hybrid_disk(
    efi_dir: PathLike,
    root_dir: PathLike,
    output_image_path: PathLike,
    recovery_dir: Optional[PathLike] = None,
) -> None:
    """Builds the 256 MiB 3-partition Hybrid MBR disk image (Part 1 = FAT16 ESP, Part 2 = AFS Root, Part 3 = Hidden AFS Recovery)."""
    out_path = Path(output_image_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    efi_part = fat_disk.build_raw_fat16_partition(efi_dir, EFI_SECTORS, "ARTAN_EFI")
    afs_part = build_raw_afs_partition(root_dir, AFS_SECTORS, "ARTAN_OS", skip_efi=True)
    if recovery_dir is not None:
        rec_part = build_raw_afs_partition(
            recovery_dir, RECOVERY_SECTORS, RECOVERY_LABEL, skip_efi=False
        )
    else:
        with tempfile.TemporaryDirectory(prefix="artan_rec_") as tmp_rec:
            stage_factory_recovery_dir(root_dir, tmp_rec)
            rec_part = build_raw_afs_partition(
                tmp_rec, RECOVERY_SECTORS, RECOVERY_LABEL, skip_efi=False
            )

    disk = bytearray(TOTAL_IMAGE_SECTORS * SECTOR_SIZE)
    _write_mbr_partition_entry(disk, 0, 0x80, 0xEF, EFI_START_LBA, EFI_SECTORS)
    _write_mbr_partition_entry(disk, 1, 0x00, 0x83, AFS_START_LBA, AFS_SECTORS)
    _write_mbr_partition_entry(disk, 2, 0x00, RECOVERY_PART_TYPE, RECOVERY_START_LBA, RECOVERY_SECTORS)
    disk[510] = 0x55
    disk[511] = 0xAA

    efi_off = EFI_START_LBA * SECTOR_SIZE
    disk[efi_off : efi_off + len(efi_part)] = efi_part

    afs_off = AFS_START_LBA * SECTOR_SIZE
    disk[afs_off : afs_off + len(afs_part)] = afs_part

    rec_off = RECOVERY_START_LBA * SECTOR_SIZE
    disk[rec_off : rec_off + len(rec_part)] = rec_part

    out_path.write_bytes(disk)


class _AfsReader:
    """Minimal read-only AFS + WAL replay parser for preserving user files across rebuilds."""

    def __init__(self, raw: bytearray) -> None:
        self.raw = raw
        if len(raw) < AFS_BLOCK_SIZE * 32 or raw[0:8] != AFS_MAGIC:
            raise ValueError("Not an AFS partition")
        self._parse_sb()
        self._replay_wal_if_needed()

    def _blk(self, idx: int) -> memoryview:
        o = idx * AFS_BLOCK_SIZE
        return memoryview(self.raw)[o : o + AFS_BLOCK_SIZE]

    def _parse_sb(self) -> None:
        b = self._blk(0)
        if _crc32(b[:160]) != struct.unpack_from("<I", b, 160)[0]:
            total_b = len(self.raw) // AFS_BLOCK_SIZE
            b = self._blk(total_b - 1)
            if _crc32(b[:160]) != struct.unpack_from("<I", b, 160)[0]:
                raise ValueError("Corrupt AFS superblock")
        self.total_blocks = struct.unpack_from("<Q", b, 16)[0]
        self.journal_start = struct.unpack_from("<Q", b, 24)[0]
        self.journal_blocks = struct.unpack_from("<I", b, 32)[0]
        self.inode_table_start = struct.unpack_from("<Q", b, 48)[0]
        self.inode_count = struct.unpack_from("<I", b, 56)[0]
        self.root_inode = struct.unpack_from("<I", b, 60)[0]

    def _replay_wal_if_needed(self) -> None:
        jhdr = self._blk(self.journal_start)
        if bytes(jhdr[0:8]) != AFS_JOURNAL_MAGIC:
            return
        state, count = struct.unpack_from("<II", jhdr, 16)
        if state != JOURNAL_STATE_COMMITTED or count == 0:
            return
        if _crc32(jhdr[:148]) != struct.unpack_from("<I", jhdr, 148)[0]:
            return
        expected_crc = struct.unpack_from("<I", jhdr, 144)[0]
        targets = [struct.unpack_from("<Q", jhdr, 24 + i * 8)[0] for i in range(count)]
        payload = bytearray()
        for i in range(count):
            payload.extend(self._blk(self.journal_start + 1 + i))
        if _crc32(payload) != expected_crc:
            return
        for i, tgt in enumerate(targets):
            if tgt < self.total_blocks:
                o = tgt * AFS_BLOCK_SIZE
                self.raw[o : o + AFS_BLOCK_SIZE] = payload[i * AFS_BLOCK_SIZE : (i + 1) * AFS_BLOCK_SIZE]
        self._parse_sb()

    def read_inode(self, ino: int) -> Optional[Dict[str, object]]:
        if ino <= 0 or ino >= self.inode_count:
            return None
        blk_idx = self.inode_table_start + (ino // AFS_INODES_PER_BLOCK)
        slot = ino % AFS_INODES_PER_BLOCK
        b = self._blk(blk_idx)
        rec = b[slot * AFS_INODE_SIZE : (slot + 1) * AFS_INODE_SIZE]
        kind = struct.unpack_from("<H", rec, 4)[0]
        if kind == INODE_KIND_FREE:
            return None
        if _crc32(rec[:252]) != struct.unpack_from("<I", rec, 252)[0]:
            return None
        flags, size = struct.unpack_from("<IQ", rec, 20)
        ind_blk = struct.unpack_from("<Q", rec, 56)[0]
        return {
            "ino": ino,
            "kind": kind,
            "flags": flags,
            "size": size,
            "indirect": ind_blk,
            "payload": bytes(rec[64:192]),
        }

    def read_data(self, inode: Dict[str, object]) -> bytes:
        size = int(inode["size"])
        if size <= 0:
            return b""
        flags = int(inode["flags"])
        payload = bytes(inode["payload"])
        if flags & INODE_FLAG_INLINE:
            return payload[: min(size, AFS_INLINE_CAP)]
        extents: List[Tuple[int, int, int]] = []
        for i in range(8):
            lb, cnt, pb = struct.unpack_from("<IIQ", payload, i * 16)
            if cnt > 0 and pb > 0:
                extents.append((lb, cnt, pb))
        ind = int(inode["indirect"])
        if ind > 0 and ind < self.total_blocks:
            ib = self._blk(ind)
            cnt = min(255, struct.unpack_from("<I", ib, 0)[0])
            for i in range(cnt):
                lb, bc, pb = struct.unpack_from("<IIQ", ib, 16 + i * 16)
                if bc > 0 and pb > 0:
                    extents.append((lb, bc, pb))
        out = bytearray(size)
        for lb, bc, pb in extents:
            dst_off = lb * AFS_BLOCK_SIZE
            if dst_off >= size:
                continue
            take = min(size - dst_off, bc * AFS_BLOCK_SIZE)
            src_off = pb * AFS_BLOCK_SIZE
            out[dst_off : dst_off + take] = self.raw[src_off : src_off + take]
        return bytes(out)

    def list_dir(self, dir_ino: int) -> List[Tuple[int, int, str]]:
        inode = self.read_inode(dir_ino)
        if not inode or int(inode["kind"]) != INODE_KIND_DIR:
            return []
        data = self.read_data(inode)
        out: List[Tuple[int, int, str]] = []
        pos = 0
        while pos + 8 <= len(data):
            ino, rec_len, nlen, kind = struct.unpack_from("<IHBB", data, pos)
            if rec_len < 8 or pos + rec_len > len(data):
                break
            if ino != 0 and nlen > 0 and 8 + nlen <= rec_len:
                try:
                    name = data[pos + 8 : pos + 8 + nlen].decode("utf-8")
                    out.append((ino, kind, name))
                except UnicodeDecodeError:
                    pass
            pos += rec_len
        return out

    def resolve_dir(self, rel_path: str) -> Optional[int]:
        cur = self.root_inode
        for part in [p for p in rel_path.replace("\\", "/").split("/") if p]:
            entries = self.list_dir(cur)
            hit = next(
                (e for e in entries if e[1] == INODE_KIND_DIR and e[2] == part),
                None,
            ) or next(
                (e for e in entries if e[1] == INODE_KIND_DIR and e[2].lower() == part.lower()),
                None,
            )
            if hit is None:
                return None
            cur = hit[0]
        return cur

    def extract_tree(self, dir_ino: int, dst_dir: Path) -> int:
        dst_dir.mkdir(parents=True, exist_ok=True)
        count = 0
        for ino, kind, name in self.list_dir(dir_ino):
            if name in (".", ".."):
                continue
            target = dst_dir / name
            if kind == INODE_KIND_DIR:
                count += self.extract_tree(ino, target)
            elif kind == INODE_KIND_FILE:
                inode = self.read_inode(ino)
                if inode is not None:
                    target.write_bytes(self.read_data(inode))
                    count += 1
        return count


def _afs_label_at(img: bytes, byte_off: int) -> str:
    raw = img[byte_off + 120 : byte_off + 152]
    nul = raw.find(0)
    if nul >= 0:
        raw = raw[:nul]
    return raw.decode("utf-8", errors="ignore").strip()


def _find_afs_partition(img: bytes) -> Optional[Tuple[int, int]]:
    if len(img) < SECTOR_SIZE:
        return None
    if img[510] == 0x55 and img[511] == 0xAA:
        for slot in range(4):
            off = 0x1BE + slot * 16
            ptype = img[off + 4]
            start_lba, sec_cnt = struct.unpack_from("<II", img, off + 8)
            if ptype == 0 or ptype == RECOVERY_PART_TYPE or start_lba == 0 or sec_cnt == 0:
                continue
            byte_off = start_lba * SECTOR_SIZE
            byte_len = sec_cnt * SECTOR_SIZE
            if byte_off + AFS_BLOCK_SIZE <= len(img) and img[byte_off : byte_off + 8] == AFS_MAGIC:
                if _afs_label_at(img, byte_off).upper() == RECOVERY_LABEL:
                    continue
                return byte_off, min(byte_len, len(img) - byte_off)
    if img[:8] == AFS_MAGIC:
        return 0, len(img)
    return None


def _find_recovery_partition(img: bytes) -> Optional[Tuple[int, int]]:
    if len(img) < SECTOR_SIZE or img[510] != 0x55 or img[511] != 0xAA:
        return None
    for slot in range(4):
        off = 0x1BE + slot * 16
        ptype = img[off + 4]
        start_lba, sec_cnt = struct.unpack_from("<II", img, off + 8)
        if ptype == 0 or start_lba == 0 or sec_cnt == 0:
            continue
        byte_off = start_lba * SECTOR_SIZE
        byte_len = sec_cnt * SECTOR_SIZE
        if byte_off + AFS_BLOCK_SIZE <= len(img) and img[byte_off : byte_off + 8] == AFS_MAGIC:
            if ptype == RECOVERY_PART_TYPE or _afs_label_at(img, byte_off).upper() == RECOVERY_LABEL:
                return byte_off, min(byte_len, len(img) - byte_off)
    return None


def preserve_recovery_snapshots(image_path: PathLike, dest_recovery_dir: PathLike) -> int:
    """Preserves saved `/snapshots` restore points from an existing `ARTAN_RECOVERY` partition."""
    img_path = Path(image_path)
    if not img_path.is_file():
        return 0
    raw_bytes = img_path.read_bytes()
    rec_span = _find_recovery_partition(raw_bytes)
    if rec_span is None:
        return 0
    byte_off, byte_len = rec_span
    try:
        reader = _AfsReader(bytearray(raw_bytes[byte_off : byte_off + byte_len]))
    except Exception:
        return 0
    dir_ino = reader.resolve_dir("snapshots")
    if dir_ino is None:
        return 0
    return reader.extract_tree(dir_ino, Path(dest_recovery_dir) / "snapshots")


def preserve_subtrees(
    image_path: PathLike,
    dest_root: PathLike,
    subtrees: Iterable[str],
) -> int:
    """Preserves persistent subtrees from an AFS disk image, or auto-migrates from a legacy FAT16 disk."""
    img_path = Path(image_path)
    if not img_path.is_file():
        return 0
    raw_bytes = img_path.read_bytes()
    afs_span = _find_afs_partition(raw_bytes)
    if afs_span is None:
        # Seamless first-time migration from legacy 64 MiB FAT16 `artan-disk.img`!
        return fat_disk.preserve_subtrees(img_path, dest_root, subtrees)

    byte_off, byte_len = afs_span
    try:
        reader = _AfsReader(bytearray(raw_bytes[byte_off : byte_off + byte_len]))
    except Exception:
        return 0

    preserved = 0
    dst_base = Path(dest_root)
    for sub in subtrees:
        rel = sub.replace("\\", "/").strip("/")
        if not rel:
            continue
        dir_ino = reader.resolve_dir(rel)
        if dir_ino is not None:
            preserved += reader.extract_tree(dir_ino, dst_base / rel)
    return preserved


if __name__ == "__main__":
    # CLI helper so `scripts/build.ps1` can share the exact same AFS builder/migrator.
    if len(sys.argv) >= 4 and sys.argv[1] == "preserve":
        n = preserve_subtrees(sys.argv[2], sys.argv[3], sys.argv[4:])
        print(n)
    elif len(sys.argv) == 5 and sys.argv[1] == "build":
        build_hybrid_disk(sys.argv[2], sys.argv[3], sys.argv[4])
    else:
        print("Usage: afs_disk.py preserve <img> <dest> <subtrees...> | build <efi_dir> <root_dir> <out_img>")
        sys.exit(2)
