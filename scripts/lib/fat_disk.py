"""Artan OS Raw MBR + FAT16 Disk Image Builder & State Preserver.

Pure-Python zero-dependency equivalent of ``scripts/dotnet/FatDiskBuilder.cs``.
Constructs deterministic 64 MiB MBR (``0xEF`` EFI System Partition at LBA 2048)
and VFAT Long-File-Name-enabled FAT16 filesystems, raw FAT16 EFI partitions
for El Torito UEFI ISOs, and preserves persistent subtrees across rebuilds.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
import struct
from typing import Iterable, List, Optional, Set, Tuple, Union

SECTOR_SIZE = 512
TOTAL_IMAGE_SECTORS = 131072  # 64 MiB
PART_START_LBA = 2048  # 1 MiB alignment
PART_SECTORS = TOTAL_IMAGE_SECTORS - PART_START_LBA  # 129024 sectors (63 MiB)

SECTORS_PER_CLUSTER = 4  # 2048 B per cluster -> 32,183 clusters (canonical FAT16)
RESERVED_SECTORS = 4
NUM_FATS = 2
ROOT_ENTRIES = 512  # 32 sectors
FAT_SIZE_SECTORS = 128  # 32,768 16-bit entries
ROOT_DIR_SECTORS = (ROOT_ENTRIES * 32) // SECTOR_SIZE  # 32
FIRST_DATA_SECTOR = RESERVED_SECTORS + (NUM_FATS * FAT_SIZE_SECTORS) + ROOT_DIR_SECTORS  # 292
CLUSTER_BYTES = SECTORS_PER_CLUSTER * SECTOR_SIZE  # 2048

LFN_OFFSETS = (1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30)

PathLike = Union[str, Path]


@dataclass
class _ParsedEntry:
    name: str
    is_dir: bool
    first_cluster: int
    size: int


def _read_u16(b: bytes | bytearray, off: int) -> int:
    return b[off] | (b[off + 1] << 8)


def _read_u32(b: bytes | bytearray, off: int) -> int:
    return (
        b[off]
        | (b[off + 1] << 8)
        | (b[off + 2] << 16)
        | (b[off + 3] << 24)
    )


def _write_u16(b: bytearray, off: int, val: int) -> None:
    b[off] = val & 0xFF
    b[off + 1] = (val >> 8) & 0xFF


def _write_u32(b: bytearray, off: int, val: int) -> None:
    b[off] = val & 0xFF
    b[off + 1] = (val >> 8) & 0xFF
    b[off + 2] = (val >> 16) & 0xFF
    b[off + 3] = (val >> 24) & 0xFF


def _write_ascii_padded(b: bytearray, off: int, text: str, length: int) -> None:
    raw = text.encode("ascii", errors="replace")[:length]
    b[off : off + length] = raw.ljust(length, b" ")


def _encode_fat_datetime(dt: datetime) -> Tuple[int, int]:
    yr = max(1980, min(2107, dt.year)) - 1980
    fat_date = (yr << 9) | (dt.month << 5) | dt.day
    fat_time = (dt.hour << 11) | (dt.minute << 5) | (dt.second // 2)
    return fat_date, fat_time


def _is_clean_upper_83(s: str) -> bool:
    for c in s:
        if not (("A" <= c <= "Z") or ("0" <= c <= "9") or c in ("_", "-")):
            return False
    return True


def _generate_short11(name: str, used: Set[str]) -> Tuple[bytes, bool]:
    trimmed = name.strip(" .")
    dot = trimmed.rfind(".")
    stem = trimmed[:dot] if dot > 0 else trimmed
    ext = trimmed[dot + 1 :] if dot > 0 else ""
    extra_dot = "." in stem

    clean83 = (
        not extra_dot
        and 1 <= len(stem) <= 8
        and len(ext) <= 3
        and _is_clean_upper_83(stem)
        and _is_clean_upper_83(ext)
        and trimmed == name
    )
    if clean83:
        key = stem.ljust(8, " ") + ext.ljust(3, " ")
        if key not in used:
            used.add(key)
            return key.encode("ascii"), False

    sb_stem = []
    for c in stem:
        if len(sb_stem) >= 6:
            break
        if c.isascii() and (c.isalnum() or c in ("_", "-")):
            sb_stem.append(c.upper())
    stem_str = "".join(sb_stem) or "ARTAN"

    sb_ext = []
    for c in ext:
        if len(sb_ext) >= 3:
            break
        if c.isascii() and (c.isalnum() or c in ("_", "-")):
            sb_ext.append(c.upper())
    ext_str = "".join(sb_ext)

    for n in range(1, 1000):
        sfx = f"~{n}"
        max_len = max(1, 8 - len(sfx))
        pre = stem_str[:max_len]
        key = (pre + sfx).ljust(8, " ") + ext_str.ljust(3, " ")
        if key not in used:
            used.add(key)
            return key.encode("ascii"), True

    raise RuntimeError("Too many short-name collisions in FAT16 directory.")


def _lfn_checksum(short11: bytes) -> int:
    s = 0
    for byte in short11:
        s = (((0x80 if (s & 1) else 0x00) + (s >> 1) + byte) & 0xFF)
    return s


def _make_raw_short_entry(
    raw11_ascii: str, attr: int, cluster: int, size: int, fat_date: int, fat_time: int
) -> bytearray:
    ent = bytearray(32)
    _write_ascii_padded(ent, 0, raw11_ascii, 11)
    ent[11] = attr
    _write_u16(ent, 14, fat_time)
    _write_u16(ent, 16, fat_date)
    _write_u16(ent, 18, fat_date)
    _write_u16(ent, 22, fat_time)
    _write_u16(ent, 24, fat_date)
    _write_u16(ent, 26, cluster)
    _write_u32(ent, 28, size)
    return ent


def _append_entry_with_optional_lfn(
    dir_stream: bytearray,
    used_short_names: Set[str],
    name: str,
    attr: int,
    first_cluster: int,
    size: int,
    fat_date: int,
    fat_time: int,
) -> None:
    short11, need_lfn = _generate_short11(name, used_short_names)
    if need_lfn:
        chk = _lfn_checksum(short11)
        utf16_units = [
            struct.unpack("<H", name[i : i + 1].encode("utf-16le")[:2])[0]
            for i in range(len(name))
        ]
        num_lfn = max(1, (len(utf16_units) + 12) // 13)
        for seq in range(num_lfn, 0, -1):
            lfn = bytearray([0xFF] * 32)
            lfn[0] = seq | (0x40 if seq == num_lfn else 0x00)
            lfn[11] = 0x0F
            lfn[12] = 0x00
            lfn[13] = chk
            lfn[26] = 0x00
            lfn[27] = 0x00
            base_idx = (seq - 1) * 13
            for k in range(13):
                idx = base_idx + k
                if idx < len(utf16_units):
                    ch = utf16_units[idx]
                elif idx == len(utf16_units):
                    ch = 0x0000
                else:
                    ch = 0xFFFF
                _write_u16(lfn, LFN_OFFSETS[k], ch)
            dir_stream.extend(lfn)

    ent = bytearray(32)
    ent[0:11] = short11
    ent[11] = attr
    _write_u16(ent, 14, fat_time)
    _write_u16(ent, 16, fat_date)
    _write_u16(ent, 18, fat_date)
    _write_u16(ent, 22, fat_time)
    _write_u16(ent, 24, fat_date)
    _write_u16(ent, 26, first_cluster)
    _write_u32(ent, 28, 0 if (attr & 0x10) else size)
    dir_stream.extend(ent)


class _FatWriterState:
    def __init__(self, img: bytearray, part_start_lba: int, part_sectors: int) -> None:
        self.img = img
        self.part_start_lba = part_start_lba
        self.part_sectors = part_sectors
        self.total_clusters = (part_sectors - FIRST_DATA_SECTOR) // SECTORS_PER_CLUSTER
        self.fat: List[int] = [0] * (FAT_SIZE_SECTORS * (SECTOR_SIZE // 2))
        self.fat[0] = 0xFFF8
        self.fat[1] = 0xFFFF
        self.next_cluster = 2
        self.fat_date, self.fat_time = _encode_fat_datetime(datetime.now())

    def alloc_cluster(self) -> int:
        if self.next_cluster >= self.total_clusters + 2:
            raise RuntimeError("FAT16 image ran out of clusters during staging.")
        c = self.next_cluster
        self.next_cluster += 1
        self.fat[c] = 0xFFFF
        return c

    def write_bytes_chain(self, first_cluster: int, data: bytes | bytearray) -> None:
        total_needed = max(1, (len(data) + CLUSTER_BYTES - 1) // CLUSTER_BYTES)
        curr = first_cluster
        for idx in range(total_needed):
            if idx > 0:
                nxt = self.alloc_cluster()
                self.fat[curr] = nxt
                curr = nxt
            disk_off = (
                self.part_start_lba
                + FIRST_DATA_SECTOR
                + (curr - 2) * SECTORS_PER_CLUSTER
            ) * SECTOR_SIZE
            src_off = idx * CLUSTER_BYTES
            copy_len = min(CLUSTER_BYTES, max(0, len(data) - src_off))
            if copy_len > 0:
                self.img[disk_off : disk_off + copy_len] = data[
                    src_off : src_off + copy_len
                ]
        self.fat[curr] = 0xFFFF

    def build_subdir_cluster(self, host_dir: Path, parent_cluster: int) -> int:
        my_cluster = self.alloc_cluster()
        dir_stream = bytearray()
        used_short: Set[str] = set()
        dir_stream.extend(
            _make_raw_short_entry(
                ".          ", 0x10, my_cluster, 0, self.fat_date, self.fat_time
            )
        )
        dir_stream.extend(
            _make_raw_short_entry(
                "..         ", 0x10, parent_cluster, 0, self.fat_date, self.fat_time
            )
        )
        self.populate_dir(host_dir, my_cluster, dir_stream, used_short)
        self.write_bytes_chain(my_cluster, dir_stream)
        return my_cluster

    def populate_dir(
        self,
        host_dir: Path,
        current_dir_cluster: int,
        dir_stream: bytearray,
        used_short: Set[str],
    ) -> None:
        entries = list(host_dir.iterdir())
        dirs = sorted((e for e in entries if e.is_dir()), key=lambda e: e.name.lower())
        files = sorted((e for e in entries if e.is_file()), key=lambda e: e.name.lower())

        for sub in dirs:
            child_cluster = self.build_subdir_cluster(sub, current_dir_cluster)
            _append_entry_with_optional_lfn(
                dir_stream,
                used_short,
                sub.name,
                0x10,
                child_cluster,
                0,
                self.fat_date,
                self.fat_time,
            )

        for f in files:
            data = f.read_bytes()
            first_cluster = 0
            if data:
                first_cluster = self.alloc_cluster()
                self.write_bytes_chain(first_cluster, data)
            _append_entry_with_optional_lfn(
                dir_stream,
                used_short,
                f.name,
                0x20,
                first_cluster,
                len(data),
                self.fat_date,
                self.fat_time,
            )


def _write_fat16_partition_into(
    img: bytearray,
    part_start_lba: int,
    part_sectors: int,
    source_root: Path,
    volume_label: str,
) -> None:
    vbr = part_start_lba * SECTOR_SIZE
    img[vbr + 0] = 0xEB
    img[vbr + 1] = 0x3C
    img[vbr + 2] = 0x90
    _write_ascii_padded(img, vbr + 3, "ARTANOS ", 8)
    _write_u16(img, vbr + 11, SECTOR_SIZE)
    img[vbr + 13] = SECTORS_PER_CLUSTER
    _write_u16(img, vbr + 14, RESERVED_SECTORS)
    img[vbr + 16] = NUM_FATS
    _write_u16(img, vbr + 17, ROOT_ENTRIES)
    if part_sectors < 65536:
        _write_u16(img, vbr + 19, part_sectors)
        _write_u32(img, vbr + 32, 0)
    else:
        _write_u16(img, vbr + 19, 0)
        _write_u32(img, vbr + 32, part_sectors)
    img[vbr + 21] = 0xF8
    _write_u16(img, vbr + 22, FAT_SIZE_SECTORS)
    _write_u16(img, vbr + 24, 63)
    _write_u16(img, vbr + 26, 255)
    _write_u32(img, vbr + 28, part_start_lba)
    img[vbr + 36] = 0x80
    img[vbr + 37] = 0x00
    img[vbr + 38] = 0x29
    _write_u32(img, vbr + 39, 0x20260601)
    _write_ascii_padded(img, vbr + 43, volume_label, 11)
    _write_ascii_padded(img, vbr + 54, "FAT16   ", 8)
    img[vbr + 510] = 0x55
    img[vbr + 511] = 0xAA

    state = _FatWriterState(img, part_start_lba, part_sectors)
    root_stream = bytearray()
    state.populate_dir(source_root, 0, root_stream, set())

    max_root_bytes = ROOT_DIR_SECTORS * SECTOR_SIZE
    if len(root_stream) > max_root_bytes:
        raise RuntimeError("Root directory entry table overflowed 512 slots.")

    root_off = (part_start_lba + RESERVED_SECTORS + NUM_FATS * FAT_SIZE_SECTORS) * SECTOR_SIZE
    img[root_off : root_off + len(root_stream)] = root_stream

    fat_bytes = struct.pack(f"<{len(state.fat)}H", *state.fat)
    fat0_off = (part_start_lba + RESERVED_SECTORS) * SECTOR_SIZE
    fat1_off = (part_start_lba + RESERVED_SECTORS + FAT_SIZE_SECTORS) * SECTOR_SIZE
    img[fat0_off : fat0_off + len(fat_bytes)] = fat_bytes
    img[fat1_off : fat1_off + len(fat_bytes)] = fat_bytes


def build_from_directory(source_root: PathLike, disk_path: PathLike) -> None:
    """Builds a fresh 64 MiB MBR + FAT16 image at ``disk_path`` from ``source_root``."""
    img = bytearray(TOTAL_IMAGE_SECTORS * SECTOR_SIZE)

    p0 = 0x1BE
    img[p0 + 0] = 0x80
    img[p0 + 1] = 0x00
    img[p0 + 2] = 0x02
    img[p0 + 3] = 0x00
    img[p0 + 4] = 0xEF  # EFI System Partition
    img[p0 + 5] = 0xFE
    img[p0 + 6] = 0xFF
    img[p0 + 7] = 0xFF
    _write_u32(img, p0 + 8, PART_START_LBA)
    _write_u32(img, p0 + 12, PART_SECTORS)
    img[510] = 0x55
    img[511] = 0xAA

    _write_fat16_partition_into(img, PART_START_LBA, PART_SECTORS, Path(source_root), "ARTAN_OS")

    out = Path(disk_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(img)


def build_raw_fat16_partition(
    source_root: PathLike, part_sectors: int, volume_label: str
) -> bytearray:
    """Builds a raw (superfloppy, zero-MBR) FAT16 EFI System Partition in memory."""
    if part_sectors < 8192 or (part_sectors % 4) != 0:
        raise ValueError(
            "part_sectors must be >= 8192 and a multiple of 4 (2048-byte ISO alignment)."
        )
    img = bytearray(part_sectors * SECTOR_SIZE)
    _write_fat16_partition_into(img, 0, part_sectors, Path(source_root), volume_label)
    return img


def _read_chain_bytes(
    img: bytes,
    part_byte_off: int,
    reserved: int,
    spc: int,
    first_data: int,
    start_cluster: int,
    exact_size: int,
) -> bytes:
    if start_cluster < 2 or exact_size == 0:
        return b""
    out = bytearray()
    cl_bytes = spc * SECTOR_SIZE
    fat_off = part_byte_off + reserved * SECTOR_SIZE
    curr = start_cluster
    guard = 0

    while 2 <= curr < 0xFFF8 and guard < 65536:
        guard += 1
        data_off = part_byte_off + (first_data + (curr - 2) * spc) * SECTOR_SIZE
        take = cl_bytes if exact_size < 0 else min(cl_bytes, exact_size - len(out))
        out.extend(img[data_off : data_off + take])
        if exact_size >= 0 and len(out) >= exact_size:
            break
        curr = _read_u16(img, fat_off + curr * 2)

    return bytes(out)


def _read_dir_bytes(
    img: bytes,
    part_byte_off: int,
    reserved: int,
    fats: int,
    fat_secs: int,
    root_secs: int,
    first_data: int,
    spc: int,
    cluster: Optional[int],
) -> bytes:
    if cluster is None:
        root_off = part_byte_off + (reserved + fats * fat_secs) * SECTOR_SIZE
        return img[root_off : root_off + root_secs * SECTOR_SIZE]
    return _read_chain_bytes(img, part_byte_off, reserved, spc, first_data, cluster, -1)


def _parse_dir(raw: bytes) -> List[_ParsedEntry]:
    result: List[_ParsedEntry] = []
    lfn_parts: List[Optional[str]] = [None] * 20
    lfn_max = 0

    for off in range(0, len(raw) - 31, 32):
        b0 = raw[off]
        if b0 == 0x00:
            break
        if b0 == 0xE5:
            lfn_max = 0
            continue

        attr = raw[off + 11]
        if attr == 0x0F:
            seq = b0 & 0x1F
            if b0 & 0x40:
                lfn_parts = [None] * 20
                lfn_max = min(seq, 20)
            if 1 <= seq <= 20:
                chars: List[str] = []
                for p in LFN_OFFSETS:
                    ch = _read_u16(raw, off + p)
                    if ch in (0x0000, 0xFFFF):
                        break
                    chars.append(chr(ch))
                lfn_parts[seq - 1] = "".join(chars)
                if seq > lfn_max:
                    lfn_max = seq
            continue

        if attr & 0x08:
            lfn_max = 0
            continue

        if lfn_max > 0:
            name = "".join(p for p in lfn_parts[:lfn_max] if p is not None)
            lfn_max = 0
        else:
            s = raw[off : off + 8].decode("ascii", errors="replace").rstrip(" ")
            e = raw[off + 8 : off + 11].decode("ascii", errors="replace").rstrip(" ")
            name = f"{s}.{e}" if e else s

        if name in ("", ".", ".."):
            continue

        result.append(
            _ParsedEntry(
                name=name,
                is_dir=(attr & 0x10) != 0,
                first_cluster=_read_u16(raw, off + 26),
                size=_read_u32(raw, off + 28),
            )
        )
    return result


def _extract_dir_recursive(
    img: bytes,
    part_byte_off: int,
    reserved: int,
    fats: int,
    fat_secs: int,
    root_secs: int,
    first_data: int,
    spc: int,
    cluster: int,
    host_dir: Path,
) -> int:
    count = 0
    raw = _read_dir_bytes(
        img, part_byte_off, reserved, fats, fat_secs, root_secs, first_data, spc, cluster
    )
    for ent in _parse_dir(raw):
        if ent.name.lower() == ".keep":
            continue
        out_path = host_dir / ent.name
        if ent.is_dir:
            out_path.mkdir(parents=True, exist_ok=True)
            if ent.first_cluster >= 2:
                count += _extract_dir_recursive(
                    img,
                    part_byte_off,
                    reserved,
                    fats,
                    fat_secs,
                    root_secs,
                    first_data,
                    spc,
                    ent.first_cluster,
                    out_path,
                )
        else:
            data = _read_chain_bytes(
                img, part_byte_off, reserved, spc, first_data, ent.first_cluster, ent.size
            )
            out_path.write_bytes(data)
            count += 1
    return count


def preserve_subtrees(
    disk_path: PathLike, dest_root: PathLike, relative_subtrees: Iterable[str]
) -> int:
    """Extracts persistent subtrees from an existing ``artan-disk.img`` into ``dest_root``."""
    dp = Path(disk_path)
    if not dp.is_file():
        return 0

    img = dp.read_bytes()
    if len(img) < (PART_START_LBA + FIRST_DATA_SECTOR + 16) * SECTOR_SIZE:
        return 0

    part_byte_off = PART_START_LBA * SECTOR_SIZE
    if img[part_byte_off + 510] != 0x55 or img[part_byte_off + 511] != 0xAA:
        return 0

    spc = img[part_byte_off + 13]
    reserved = _read_u16(img, part_byte_off + 14)
    fats = img[part_byte_off + 16]
    root_ents = _read_u16(img, part_byte_off + 17)
    fat_secs = _read_u16(img, part_byte_off + 22)
    if spc == 0 or fat_secs == 0 or root_ents == 0:
        return 0

    root_secs = ((root_ents * 32) + 511) // 512
    first_data = reserved + fats * fat_secs + root_secs
    preserved = 0
    dst_base = Path(dest_root)

    for rel in relative_subtrees:
        parts = [p for p in rel.replace("\\", "/").split("/") if p]
        dir_cluster: Optional[int] = None
        found = True
        for comp in parts:
            raw = _read_dir_bytes(
                img,
                part_byte_off,
                reserved,
                fats,
                fat_secs,
                root_secs,
                first_data,
                spc,
                dir_cluster,
            )
            match = next(
                (e for e in _parse_dir(raw) if e.is_dir and e.name.lower() == comp.lower()),
                None,
            )
            if match is None:
                found = False
                break
            dir_cluster = match.first_cluster

        if found and dir_cluster is not None:
            host_target = dst_base.joinpath(*parts)
            host_target.mkdir(parents=True, exist_ok=True)
            preserved += _extract_dir_recursive(
                img,
                part_byte_off,
                reserved,
                fats,
                fat_secs,
                root_secs,
                first_data,
                spc,
                dir_cluster,
                host_target,
            )

    return preserved
