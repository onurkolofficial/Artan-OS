"""Zero-dependency Python packager for Artan OS single-file ``*.artapp`` v1 containers.

Produces byte-for-byte identical binaries to ``scripts/dotnet/ArtAppPacker.cs``,
including CRC32 integrity and RFC 8032 Ed25519 digital signatures verified by
``shared/src/artapp.rs`` and ``kernel/src/crypto/pkg_sign.rs``.
"""

from __future__ import annotations

import hashlib
from pathlib import Path
import struct
from typing import List, Optional, Sequence, Tuple, Union
import zlib

SECTION_MANIFEST = 1
SECTION_ELF64 = 2
SECTION_ICON_PNG = 3
SECTION_ASSETS = 4
SECTION_LOCALES = 5
SECTION_INSTALL_PAYLOAD = 6
SECTION_SIGNATURE = 7

FLAG_INSTALLER = 1 << 0
FLAG_SIGNED = 1 << 1

MAGIC = b"ARTAPP\x00\x01"
HEADER_SIZE = 32
SECTION_ENTRY_SIZE = 32

SIGNING_DOMAIN = b"ARTAPP-ED25519-V1\x00"
DEFAULT_SIGNING_SEED = hashlib.sha256(
    b"Artan OS 1.0 Official Ed25519 Signing Key"
).digest()

PathLike = Union[str, Path]

# ============================================================================
# Pure-Python RFC 8032 Ed25519 Signer (Zero External Dependencies)
# ============================================================================

_ED_P = (1 << 255) - 19
_ED_L = (1 << 252) + 27742317777372353535851937790883648493
_ED_D = (-121665 * pow(121666, _ED_P - 2, _ED_P)) % _ED_P
_ED_D2 = (2 * _ED_D) % _ED_P
_ED_BY = (4 * pow(5, _ED_P - 2, _ED_P)) % _ED_P
_ED_BX2 = ((_ED_BY * _ED_BY - 1) * pow(_ED_D * _ED_BY * _ED_BY + 1, _ED_P - 2, _ED_P)) % _ED_P
_ED_BX = pow(_ED_BX2, (_ED_P + 3) // 8, _ED_P)
if (_ED_BX * _ED_BX - _ED_BX2) % _ED_P != 0:
    _ED_BX = (_ED_BX * pow(2, (_ED_P - 1) // 4, _ED_P)) % _ED_P
if _ED_BX & 1:
    _ED_BX = _ED_P - _ED_BX
_ED_BASE = (_ED_BX, _ED_BY, 1, (_ED_BX * _ED_BY) % _ED_P)


def _ed_add(
    p1: Tuple[int, int, int, int], p2: Tuple[int, int, int, int]
) -> Tuple[int, int, int, int]:
    x1, y1, z1, t1 = p1
    x2, y2, z2, t2 = p2
    a = ((y1 - x1) * (y2 - x2)) % _ED_P
    b = ((y1 + x1) * (y2 + x2)) % _ED_P
    c = (t1 * _ED_D2 * t2) % _ED_P
    d = (z1 * 2 * z2) % _ED_P
    e = (b - a) % _ED_P
    f = (d - c) % _ED_P
    g = (d + c) % _ED_P
    h = (b + a) % _ED_P
    return ((e * f) % _ED_P, (g * h) % _ED_P, (f * g) % _ED_P, (e * h) % _ED_P)


def _ed_mul(p: Tuple[int, int, int, int], s: int) -> Tuple[int, int, int, int]:
    acc = (0, 1, 1, 0)
    cur = p
    while s > 0:
        if s & 1:
            acc = _ed_add(acc, cur)
        cur = _ed_add(cur, cur)
        s >>= 1
    return acc


def _ed_encode(p: Tuple[int, int, int, int]) -> bytes:
    z_inv = pow(p[2], _ED_P - 2, _ED_P)
    x = (p[0] * z_inv) % _ED_P
    y = (p[1] * z_inv) % _ED_P
    out = bytearray(y.to_bytes(32, "little"))
    out[31] |= (x & 1) << 7
    return bytes(out)


def ed25519_sign_pair(seed: bytes, msg: bytes) -> Tuple[bytes, bytes]:
    """Returns `(pubkey_32, sig_64)` per RFC 8032 §5.1.6."""
    h = hashlib.sha512(seed).digest()
    a_bytes = bytearray(h[:32])
    a_bytes[0] &= 248
    a_bytes[31] &= 127
    a_bytes[31] |= 64
    a_int = int.from_bytes(a_bytes, "little")
    prefix = h[32:64]

    pub = _ed_encode(_ed_mul(_ED_BASE, a_int))
    r = int.from_bytes(hashlib.sha512(prefix + msg).digest(), "little") % _ED_L
    r_enc = _ed_encode(_ed_mul(_ED_BASE, r))
    k = int.from_bytes(hashlib.sha512(r_enc + pub + msg).digest(), "little") % _ED_L
    s = (r + k * a_int) % _ED_L
    return pub, r_enc + s.to_bytes(32, "little")


def crc32(data: bytes | bytearray | memoryview) -> int:
    """Computes IEEE 802.3 CRC-32 matching ``shared/src/artapp.rs``."""
    return zlib.crc32(data) & 0xFFFFFFFF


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


def build_locales_bundle(locales_dir: Optional[PathLike]) -> Optional[bytes]:
    """Builds a multi-locale UTF-8 ``.artloc`` bundle (``@@locale=...``)."""
    if not locales_dir:
        return None
    p = Path(locales_dir)
    if p.is_file():
        return p.read_bytes()
    if not p.is_dir():
        return None

    files = sorted(
        (f for f in p.iterdir() if f.is_file() and f.suffix.lower() == ".artloc"),
        key=lambda f: f.name.lower(),
    )
    if not files:
        return None

    chunks: List[str] = []
    for f in files:
        text = f.read_text(encoding="utf-8-sig")
        loc_code = f.stem
        for line in text.splitlines():
            t = line.strip()
            if t.startswith("@locale="):
                parsed = t[8:].strip().strip('"')
                if parsed:
                    loc_code = parsed
                break
            if t.startswith("["):
                break
        chunks.append(f"@@locale={loc_code}\n")
        norm = text.replace("\r\n", "\n")
        chunks.append(norm)
        if not norm.endswith("\n"):
            chunks.append("\n")

    return "".join(chunks).encode("utf-8")


def write_container(
    sections: Sequence[Tuple[int, bytes]],
    header_flags: int,
    out_path: PathLike,
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
) -> int:
    """Serializes sections into a CRC32 + Ed25519 verified ``*.artapp`` v1 binary file."""
    final_sections = list(sections)
    flags = header_flags

    if signing_seed:
        digest = _compute_signing_digest(final_sections)
        pub, sig = ed25519_sign_pair(signing_seed, digest)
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
        sec_crc = crc32(payload)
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

    payload_crc = crc32(memoryview(buf)[HEADER_SIZE:])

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
    icon_path: Optional[PathLike] = None,
    locales_dir: Optional[PathLike] = None,
    out_path: PathLike = "",
) -> int:
    """Packs manifest, static ELF64 binary, optional PNG icon, and optional locales."""
    manifest_data = Path(manifest_path).read_bytes()
    elf_data = Path(elf_path).read_bytes()
    if len(elf_data) < 4 or elf_data[:4] != b"\x7fELF":
        raise ValueError(f"Input ELF is not a valid ELF64 binary: {elf_path}")

    sections: List[Tuple[int, bytes]] = [
        (SECTION_MANIFEST, manifest_data),
        (SECTION_ELF64, elf_data),
    ]

    if icon_path:
        ip = Path(icon_path)
        if ip.is_file():
            sections.append((SECTION_ICON_PNG, ip.read_bytes()))

    locales_bundle = build_locales_bundle(locales_dir)
    if locales_bundle:
        sections.append((SECTION_LOCALES, locales_bundle))

    return write_container(sections, 0, out_path)


def pack_installer(
    manifest_path: PathLike,
    inner_artapp_path: PathLike,
    icon_path: Optional[PathLike] = None,
    out_setup_path: PathLike = "",
) -> int:
    """Packs a self-contained Setup/Installer ``*.artapp`` embedding ``inner_artapp_path``."""
    manifest_data = Path(manifest_path).read_bytes()
    inner_payload = Path(inner_artapp_path).read_bytes()
    if len(inner_payload) < 32 or inner_payload[:3] != b"ART":
        raise ValueError(
            f"Inner payload is not a valid .artapp package: {inner_artapp_path}"
        )

    sections: List[Tuple[int, bytes]] = [
        (SECTION_MANIFEST, manifest_data),
        (SECTION_INSTALL_PAYLOAD, inner_payload),
    ]

    if icon_path:
        ip = Path(icon_path)
        if ip.is_file():
            sections.append((SECTION_ICON_PNG, ip.read_bytes()))

    return write_container(sections, FLAG_INSTALLER, out_setup_path)
