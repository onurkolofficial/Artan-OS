"""Artan OS Zero-Dependency UEFI El Torito ISO9660 Image Builder.

Pure-Python equivalent of ``scripts/dotnet/IsoImageBuilder.cs``.
Constructs a standards-compliant ECMA-119 (ISO 9660) + El Torito UEFI
(``Platform 0xEF``, No-Emulation) bootable optical disc image
(``build/artan-os.iso``) directly from a raw FAT16 EFI System Partition image —
requiring zero external tools (``xorriso``, ``mkisofs``, ``oscdimg``).
"""

from __future__ import annotations

from datetime import datetime, timezone
from pathlib import Path
import struct
from typing import Union

ISO_SECTOR = 2048

LBA_PVD = 16
LBA_BOOT_RECORD = 17
LBA_TERMINATOR = 18
LBA_BOOT_CATALOG = 19
LBA_PATH_TABLE_L = 20
LBA_PATH_TABLE_M = 21
LBA_ROOT_DIR = 22
LBA_README = 23
LBA_EFI_IMAGE = 24
TRAILING_PAD_SECTORS = 150  # Standard 300 KiB optical read-ahead pad

PathLike = Union[str, Path]


def _write_ascii(buf: bytearray, off: int, text: str) -> None:
    raw = text.encode("ascii")
    buf[off : off + len(raw)] = raw


def _write_ascii_padded(buf: bytearray, off: int, text: str, length: int) -> None:
    raw = text.encode("ascii")[:length]
    buf[off : off + length] = raw.ljust(length, b" ")


def _write_le_u16(buf: bytearray, off: int, v: int) -> None:
    struct.pack_into("<H", buf, off, v & 0xFFFF)


def _write_be_u16(buf: bytearray, off: int, v: int) -> None:
    struct.pack_into(">H", buf, off, v & 0xFFFF)


def _write_both_u16(buf: bytearray, off: int, v: int) -> None:
    _write_le_u16(buf, off, v)
    _write_be_u16(buf, off + 2, v)


def _write_le_u32(buf: bytearray, off: int, v: int) -> None:
    struct.pack_into("<I", buf, off, v & 0xFFFFFFFF)


def _write_be_u32(buf: bytearray, off: int, v: int) -> None:
    struct.pack_into(">I", buf, off, v & 0xFFFFFFFF)


def _write_both_u32(buf: bytearray, off: int, v: int) -> None:
    _write_le_u32(buf, off, v)
    _write_be_u32(buf, off + 4, v)


def _write_pvd_timestamp(buf: bytearray, off: int, dt: datetime) -> None:
    s = f"{dt.year:04d}{dt.month:02d}{dt.day:02d}{dt.hour:02d}{dt.minute:02d}{dt.second:02d}00"
    _write_ascii(buf, off, s)
    buf[off + 16] = 0


def _write_pvd_empty_timestamp(buf: bytearray, off: int) -> None:
    _write_ascii(buf, off, "0000000000000000")
    buf[off + 16] = 0


def _build_dir_record(
    lba: int, data_len: int, flags: int, ident: bytes, dt: datetime
) -> bytearray:
    raw_len = 33 + len(ident)
    rec_len = raw_len if (raw_len % 2 == 0) else raw_len + 1
    rec = bytearray(rec_len)
    rec[0] = rec_len
    rec[1] = 0
    _write_both_u32(rec, 2, lba)
    _write_both_u32(rec, 10, data_len)
    rec[18] = max(0, dt.year - 1900)
    rec[19] = dt.month
    rec[20] = dt.day
    rec[21] = dt.hour
    rec[22] = dt.minute
    rec[23] = dt.second
    rec[24] = 0  # UTC offset
    rec[25] = flags
    rec[26] = 0
    rec[27] = 0
    _write_both_u16(rec, 28, 1)
    rec[32] = len(ident)
    rec[33 : 33 + len(ident)] = ident
    return rec


def build_uefi_iso(efi_partition_image: bytes | bytearray, iso_path: PathLike) -> int:
    """Writes a bootable UEFI El Torito ISO9660 image at ``iso_path``."""
    if not efi_partition_image or len(efi_partition_image) < 4096:
        raise ValueError("EFI partition image is empty or invalid.")
    if len(efi_partition_image) % ISO_SECTOR != 0:
        raise ValueError("EFI partition image byte length must be a multiple of 2048.")

    readme_bytes = (
        "Artan OS 1.0 - 64-bit Bare-Metal UEFI Live ISO\r\n"
        "==============================================\r\n\r\n"
        "VirtualBox Quick Setup:\r\n"
        "  1. Type: Other | Version: Other/Unknown (64-bit)\r\n"
        "  2. Memory: 2048 MB or 4096 MB | CPUs: 2-4\r\n"
        "  3. System -> Motherboard -> Enable EFI (required!)\r\n"
        "  4. System -> Motherboard -> Pointing Device: USB Tablet (USB 3.0 xHCI) or PS/2 Mouse\r\n"
        "  5. Display -> Video Memory: 64-128 MB | Graphics: VMSVGA or VBoxSVGA\r\n"
        "  6. Storage -> Attach artan-os.iso to Optical Drive (IDE or SATA)\r\n"
        "  7. Start VM! Artan OS boots directly into a writable Live RAM-Disk session.\r\n"
    ).encode("ascii")
    if len(readme_bytes) > ISO_SECTOR:
        raise RuntimeError("README.TXT exceeded one 2048-byte ISO sector.")

    efi_iso_sectors = len(efi_partition_image) // ISO_SECTOR
    total_iso_sectors = LBA_EFI_IMAGE + efi_iso_sectors + TRAILING_PAD_SECTORS

    iso = bytearray(total_iso_sectors * ISO_SECTOR)
    now = datetime.now(timezone.utc)

    # 1. Sector 16: ISO 9660 Primary Volume Descriptor (PVD)
    pvd = LBA_PVD * ISO_SECTOR
    iso[pvd + 0] = 0x01
    _write_ascii(iso, pvd + 1, "CD001")
    iso[pvd + 6] = 0x01
    _write_ascii_padded(iso, pvd + 8, "ARTAN OS X86_64", 32)
    _write_ascii_padded(iso, pvd + 40, "ARTAN_OS_LIVE", 32)
    _write_both_u32(iso, pvd + 80, total_iso_sectors)
    _write_both_u16(iso, pvd + 120, 1)
    _write_both_u16(iso, pvd + 124, 1)
    _write_both_u16(iso, pvd + 128, ISO_SECTOR)
    _write_both_u32(iso, pvd + 132, 10)
    _write_le_u32(iso, pvd + 140, LBA_PATH_TABLE_L)
    _write_be_u32(iso, pvd + 148, LBA_PATH_TABLE_M)

    root_dot = _build_dir_record(LBA_ROOT_DIR, ISO_SECTOR, 0x02, b"\x00", now)
    iso[pvd + 156 : pvd + 156 + len(root_dot)] = root_dot

    _write_ascii_padded(iso, pvd + 190, "ARTAN_OS", 128)
    _write_ascii_padded(iso, pvd + 318, "ARTAN OS PROJECT", 128)
    _write_ascii_padded(iso, pvd + 446, "ARTAN OS ISO BUILDER", 128)
    _write_ascii_padded(iso, pvd + 574, "ARTAN OS 1.0 UEFI LIVE ISO", 128)
    _write_ascii_padded(iso, pvd + 702, "", 37)
    _write_ascii_padded(iso, pvd + 739, "", 37)
    _write_ascii_padded(iso, pvd + 776, "", 37)
    _write_pvd_timestamp(iso, pvd + 813, now)
    _write_pvd_timestamp(iso, pvd + 830, now)
    _write_pvd_empty_timestamp(iso, pvd + 847)
    _write_pvd_timestamp(iso, pvd + 864, now)
    iso[pvd + 881] = 0x01

    # 2. Sector 17: El Torito Boot Record Volume Descriptor
    br = LBA_BOOT_RECORD * ISO_SECTOR
    iso[br + 0] = 0x00
    _write_ascii(iso, br + 1, "CD001")
    iso[br + 6] = 0x01
    _write_ascii(iso, br + 7, "EL TORITO SPECIFICATION")
    _write_le_u32(iso, br + 71, LBA_BOOT_CATALOG)

    # 3. Sector 18: Volume Descriptor Set Terminator
    term = LBA_TERMINATOR * ISO_SECTOR
    iso[term + 0] = 0xFF
    _write_ascii(iso, term + 1, "CD001")
    iso[term + 6] = 0x01

    # 4. Sector 19: El Torito Boot Catalog (UEFI Platform 0xEF, No Emulation)
    cat = LBA_BOOT_CATALOG * ISO_SECTOR
    iso[cat + 0] = 0x01
    iso[cat + 1] = 0xEF  # UEFI
    _write_ascii(iso, cat + 4, "Artan OS UEFI")
    iso[cat + 30] = 0x55
    iso[cat + 31] = 0xAA

    total_sum = 0
    for i in range(0, 32, 2):
        if i == 28:
            continue
        total_sum = (total_sum + (iso[cat + i] | (iso[cat + i + 1] << 8))) & 0xFFFF
    checksum = (0x10000 - total_sum) & 0xFFFF
    _write_le_u16(iso, cat + 28, checksum)

    # Initial / Default Boot Entry (bytes 32..63)
    d = cat + 32
    sectors_512 = len(efi_partition_image) // 512
    # Per UEFI Spec 13.3.2.1: exact 512-byte sector count when <= 65535; else 0 (full image).
    catalog_sector_count = sectors_512 if sectors_512 <= 0xFFFF else 0
    iso[d + 0] = 0x88  # Bootable
    iso[d + 1] = 0x00  # No Emulation
    _write_le_u16(iso, d + 2, 0x0000)
    iso[d + 4] = 0x00
    iso[d + 5] = 0x00
    _write_le_u16(iso, d + 6, catalog_sector_count)
    _write_le_u32(iso, d + 8, LBA_EFI_IMAGE)

    # 5. Sectors 20 & 21: Type-L and Type-M Path Tables
    ptl = LBA_PATH_TABLE_L * ISO_SECTOR
    iso[ptl + 0] = 1
    iso[ptl + 1] = 0
    _write_le_u32(iso, ptl + 2, LBA_ROOT_DIR)
    _write_le_u16(iso, ptl + 6, 1)
    iso[ptl + 8] = 0x00

    ptm = LBA_PATH_TABLE_M * ISO_SECTOR
    iso[ptm + 0] = 1
    iso[ptm + 1] = 0
    _write_be_u32(iso, ptm + 2, LBA_ROOT_DIR)
    _write_be_u16(iso, ptm + 6, 1)
    iso[ptm + 8] = 0x00

    # 6. Sector 22: Root Directory Records (., .., EFIBOOT.IMG;1, README.TXT;1)
    dir_off = LBA_ROOT_DIR * ISO_SECTOR
    records = (
        _build_dir_record(LBA_ROOT_DIR, ISO_SECTOR, 0x02, b"\x00", now),
        _build_dir_record(LBA_ROOT_DIR, ISO_SECTOR, 0x02, b"\x01", now),
        _build_dir_record(LBA_EFI_IMAGE, len(efi_partition_image), 0x00, b"EFIBOOT.IMG;1", now),
        _build_dir_record(LBA_README, len(readme_bytes), 0x00, b"README.TXT;1", now),
    )
    for rec in records:
        iso[dir_off : dir_off + len(rec)] = rec
        dir_off += len(rec)

    # 7. Sector 23: README.TXT & Sectors 24+: Embedded FAT16 EFI Partition
    readme_off = LBA_README * ISO_SECTOR
    iso[readme_off : readme_off + len(readme_bytes)] = readme_bytes
    efi_off = LBA_EFI_IMAGE * ISO_SECTOR
    iso[efi_off : efi_off + len(efi_partition_image)] = efi_partition_image

    out = Path(iso_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(iso)
    return len(iso)
