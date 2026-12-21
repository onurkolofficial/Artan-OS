"""Zero-dependency Python packager for Artan OS single-file ``*.artdrv`` v1 drivers.

Produces byte-for-byte identical binaries to ``scripts/dotnet/ArtDrvPacker.cs``,
including CRC32 integrity and RFC 8032 Ed25519 digital signatures verified by
``shared/src/artdrv.rs`` and ``kernel/src/crypto/pkg_sign.rs``.
"""

from __future__ import annotations

import hashlib
from pathlib import Path
import struct
from typing import List, Optional, Sequence, Tuple, Union

from . import artapp_packer

SECTION_MANIFEST = 1
SECTION_ELF64 = 2
SECTION_FIRMWARE = 3
SECTION_CONFIG = 4
SECTION_SIGNATURE = 7

FLAG_SYSTEM = 1 << 0
FLAG_SIGNED = 1 << 1
FLAG_AUTOLOAD = 1 << 2
FLAG_THIRD_PARTY = 1 << 3

MAGIC = b"ARTDRV\x00\x01"
HEADER_SIZE = 32
SECTION_ENTRY_SIZE = 32

SIGNING_DOMAIN = b"ARTDRV-ED25519-V1\x00"
DEFAULT_SIGNING_SEED = artapp_packer.DEFAULT_SIGNING_SEED

PathLike = Union[str, Path]


def _align8(n: int) -> int:
    return (n + 7) & ~7


def _compute_signing_digest(sections: Sequence[Tuple[int, bytes]]) -> bytes:
    h = hashlib.sha256()
    h.update(SIGNING_DOMAIN)
    for kind, payload in sections:
        if kind == SECTION_SIGNATURE:
            continue
        h.update(struct.pack("<HQ", kind, len(payload)))
        h.update(payload)
    return h.digest()


def _parse_autoload_flag(manifest_bytes: bytes) -> bool:
    try:
        text = manifest_bytes.decode("utf-8", errors="ignore")
    except Exception:
        return False
    for line in text.splitlines():
        t = line.strip()
        if t.startswith("autoload="):
            val = t.split("=", 1)[1].strip().lower()
            return val in ("true", "1", "on", "yes")
    return False


def write_container(
    sections: Sequence[Tuple[int, bytes]],
    header_flags: int,
    out_path: PathLike,
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
) -> int:
    """Serializes sections into a CRC32 + Ed25519 verified ``*.artdrv`` v1 binary file."""
    final_sections = list(sections)
    flags = header_flags

    if signing_seed:
        digest = _compute_signing_digest(final_sections)
        pub, sig = artapp_packer.ed25519_sign_pair(signing_seed, digest)
        final_sections.append((SECTION_SIGNATURE, pub + sig))
        flags |= FLAG_SIGNED

    dir_end = HEADER_SIZE + len(final_sections) * SECTION_ENTRY_SIZE
    cursor = _align8(dir_end)

    offsets: List[int] = []
    for _, payload in final_sections:
        offsets.append(cursor)
        cursor = _align8(cursor + len(payload))

    total_size = cursor
    buf = bytearray(total_size)

    for idx, (kind, payload) in enumerate(final_sections):
        sec_off = HEADER_SIZE + idx * SECTION_ENTRY_SIZE
        sec_crc = artapp_packer.crc32(payload)
        struct.pack_into(
            "<HHIQQII",
            buf,
            sec_off,
            kind,
            0,
            0,
            offsets[idx],
            len(payload),
            sec_crc,
            0,
        )
        buf[offsets[idx] : offsets[idx] + len(payload)] = payload

    payload_crc = artapp_packer.crc32(memoryview(buf)[HEADER_SIZE:])

    buf[0:8] = MAGIC
    struct.pack_into(
        "<HHIQII",
        buf,
        8,
        1,
        1,
        len(final_sections),
        total_size,
        payload_crc,
        flags,
    )

    out = Path(out_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(buf)
    return total_size


def pack(
    manifest_path: PathLike,
    elf_path: PathLike,
    out_path: PathLike,
    firmware_path: Optional[PathLike] = None,
    config_path: Optional[PathLike] = None,
    is_system: bool = False,
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
) -> int:
    """Packs driver manifest, static ELF64 binary, and optional firmware/config into ``*.artdrv``."""
    manifest_data = Path(manifest_path).read_bytes()
    elf_data = Path(elf_path).read_bytes()
    if len(elf_data) < 4 or elf_data[:4] != b"\x7fELF":
        raise ValueError(f"Input driver ELF is not a valid ELF64 binary: {elf_path}")

    sections: List[Tuple[int, bytes]] = [
        (SECTION_MANIFEST, manifest_data),
        (SECTION_ELF64, elf_data),
    ]

    if firmware_path:
        fp = Path(firmware_path)
        if fp.is_file():
            sections.append((SECTION_FIRMWARE, fp.read_bytes()))

    if config_path:
        cp = Path(config_path)
        if cp.is_file():
            sections.append((SECTION_CONFIG, cp.read_bytes()))

    flags = FLAG_SYSTEM if is_system else FLAG_THIRD_PARTY
    if _parse_autoload_flag(manifest_data):
        flags |= FLAG_AUTOLOAD

    return write_container(sections, flags, out_path, signing_seed=signing_seed)
