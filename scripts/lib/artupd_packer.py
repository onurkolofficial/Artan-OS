"""Zero-dependency Python packager for Artan OS signed ``*.artupd`` OTA update containers.

Produces byte-for-byte compatible binaries for ``shared/src/artupd.rs`` and
``kernel/src/crypto/pkg_sign.rs`` (CRC-32, per-file SHA-256, and RFC 8032 Ed25519
digital signatures), plus signed ``manifest.cfg`` files for Cloud Run distribution.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import struct
from typing import List, Optional, Sequence, Tuple, Union

try:
    from .artapp_packer import DEFAULT_SIGNING_SEED, crc32, ed25519_sign_pair
except ImportError:
    from artapp_packer import DEFAULT_SIGNING_SEED, crc32, ed25519_sign_pair  # type: ignore

ARTUPD_MAGIC = b"ARTUPD\x00\x01"
ARTUPD_VERSION = 1
ARTUPD_HEADER_SIZE = 160
ARTUPD_ENTRY_SIZE = 128

FLAG_SIGNED = 1 << 0
FLAG_INCLUDES_KERNEL = 1 << 1
FLAG_REBOOT_REQUIRED = 1 << 2

ACTION_WRITE_FILE = 1
ACTION_DELETE_FILE = 2
ACTION_SIGNATURE = 7

VOL_ROOT_VFS = 0
VOL_EFI_ESP = 1

UPD_DOMAIN_TAG = b"ARTUPD-ED25519-V1\x00"
MANIFEST_DOMAIN_TAG = b"ARTAN-UPDATE-ED25519-V1\x00"

HEADER_STRUCT = struct.Struct("<8sIIIIQ32s32s16s48s")
ENTRY_STRUCT = struct.Struct("<BBHIQQ32s72s")

assert HEADER_STRUCT.size == ARTUPD_HEADER_SIZE
assert ENTRY_STRUCT.size == ARTUPD_ENTRY_SIZE

PathLike = Union[str, Path]


@dataclass
class UpdateEntrySpec:
    action: int
    target_vol: int
    dest_path: str
    payload: bytes = b""
    flags: int = 0


def _pad_utf8(text: str, width: int) -> bytes:
    raw = text.encode("utf-8")[:width]
    return raw + (b"\x00" * (width - len(raw)))


def _align8(n: int) -> int:
    return (n + 7) & ~7


def _validate_entry_spec(spec: UpdateEntrySpec) -> None:
    p = spec.dest_path.strip()
    if not p or ".." in p or "\\" in p or "\x00" in p:
        raise ValueError(f"Unsafe update destination path: {spec.dest_path!r}")
    if len(p.encode("utf-8")) > 72:
        raise ValueError(f"Update destination path exceeds 72 bytes: {p!r}")
    if spec.target_vol == VOL_ROOT_VFS:
        if not (
            p.startswith("/System/")
            or p.startswith("/Boot/")
            or p.startswith("/Data/System/")
        ):
            raise ValueError(
                f"ROOT_VFS update path must start with /System/, /Boot/, or /Data/System/: {p!r}"
            )
    elif spec.target_vol == VOL_EFI_ESP:
        rel = p.lstrip("/")
        if not (rel.startswith("Boot/") or rel.startswith("EFI/BOOT/")):
            raise ValueError(
                f"EFI_ESP update path must start with Boot/ or EFI/BOOT/: {p!r}"
            )
    else:
        raise ValueError(f"Unknown target volume: {spec.target_vol}")


def pack_artupd(
    *,
    target_version: str,
    min_version: str,
    channel: str,
    summary: str,
    entries: Sequence[UpdateEntrySpec],
    output_path: PathLike,
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
    reboot_required: bool = True,
) -> Tuple[Path, bytes, str]:
    """Serializes ``entries`` into a CRC-32 + SHA-256 + Ed25519 signed ``*.artupd`` file.

    Returns ``(output_path, raw_bytes, sha256_hex)``.
    """
    if not target_version.strip():
        raise ValueError("target_version cannot be empty")
    if not entries:
        raise ValueError("At least one update entry is required")

    includes_kernel = False
    prepared: List[Tuple[int, int, int, bytes, bytes, bytes]] = []
    for spec in entries:
        _validate_entry_spec(spec)
        if spec.target_vol == VOL_EFI_ESP:
            includes_kernel = True
        payload = spec.payload if spec.action == ACTION_WRITE_FILE else b""
        file_sha = hashlib.sha256(payload).digest() if spec.action == ACTION_WRITE_FILE else (b"\x00" * 32)
        path_bytes = _pad_utf8(spec.dest_path.strip(), 72)
        prepared.append((spec.action, spec.target_vol, spec.flags, path_bytes, file_sha, payload))

    flags = 0
    if signing_seed is not None:
        flags |= FLAG_SIGNED
    if includes_kernel:
        flags |= FLAG_INCLUDES_KERNEL
    if reboot_required:
        flags |= FLAG_REBOOT_REQUIRED

    ver_b = _pad_utf8(target_version.strip(), 32)
    min_b = _pad_utf8(min_version.strip(), 32)
    ch_b = _pad_utf8(channel.strip().lower() or "stable", 16)
    sum_b = _pad_utf8(summary.strip(), 48)

    # Canonical digest MUST match kernel/src/crypto/pkg_sign.rs::compute_artupd_digest() byte-for-byte.
    if signing_seed is not None:
        h = hashlib.sha256()
        h.update(UPD_DOMAIN_TAG)
        h.update(struct.pack("<II", ARTUPD_VERSION, flags))
        h.update(ver_b)
        h.update(min_b)
        h.update(ch_b)
        h.update(sum_b)
        for action, tvol, eflags, path_b, file_sha, payload in prepared:
            h.update(struct.pack("<BBIQ", action, tvol, eflags, len(payload)))
            h.update(path_b)
            h.update(file_sha)
            h.update(payload)
        digest = h.digest()
        pub, sig = ed25519_sign_pair(signing_seed, digest)
        prepared.append(
            (ACTION_SIGNATURE, VOL_ROOT_VFS, 0, b"\x00" * 72, b"\x00" * 32, pub + sig)
        )

    entry_count = len(prepared)
    dir_end = ARTUPD_HEADER_SIZE + entry_count * ARTUPD_ENTRY_SIZE
    cursor = _align8(dir_end)

    offsets: List[int] = []
    for _, _, _, _, _, payload in prepared:
        if payload:
            offsets.append(cursor)
            cursor = _align8(cursor + len(payload))
        else:
            offsets.append(0)

    total_size = cursor
    buf = bytearray(total_size)

    for idx, (action, tvol, eflags, path_b, file_sha, payload) in enumerate(prepared):
        off = offsets[idx]
        entry_raw = ENTRY_STRUCT.pack(
            action,
            tvol,
            0,
            eflags,
            off,
            len(payload),
            file_sha,
            path_b,
        )
        e_pos = ARTUPD_HEADER_SIZE + idx * ARTUPD_ENTRY_SIZE
        buf[e_pos : e_pos + ARTUPD_ENTRY_SIZE] = entry_raw
        if payload:
            buf[off : off + len(payload)] = payload

    payload_crc = crc32(memoryview(buf)[ARTUPD_HEADER_SIZE:])
    hdr_raw = HEADER_STRUCT.pack(
        ARTUPD_MAGIC,
        ARTUPD_VERSION,
        flags,
        entry_count,
        payload_crc,
        total_size,
        ver_b,
        min_b,
        ch_b,
        sum_b,
    )
    buf[0:ARTUPD_HEADER_SIZE] = hdr_raw

    raw_bytes = bytes(buf)
    sha_hex = hashlib.sha256(raw_bytes).hexdigest()
    out = Path(output_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(raw_bytes)
    return out, raw_bytes, sha_hex


def generate_signed_manifest(
    *,
    version: str,
    min_version: str,
    channel: str,
    package_url: str,
    package_size: int,
    package_sha256: str,
    includes_kernel: bool,
    summary: str,
    notes: str,
    released_at: Optional[str] = None,
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
) -> Tuple[str, dict]:
    """Builds a canonical ``manifest.cfg`` signed with ``ARTAN-UPDATE-ED25519-V1``
    matching ``kernel/src/crypto/pkg_sign.rs::verify_update_manifest()`` plus a JSON metadata dict.
    """
    rel_date = released_at or datetime.now(timezone.utc).strftime("%Y-%m-%d")
    clean = lambda s: " ".join(s.replace("\r", " ").replace("\n", " ").split())
    fields = [
        ("version", clean(version)),
        ("min_version", clean(min_version)),
        ("channel", clean(channel).lower() or "stable"),
        ("released_at", clean(rel_date)),
        ("package_url", clean(package_url)),
        ("package_size", str(package_size)),
        ("package_sha256", clean(package_sha256).lower()),
        ("includes_kernel", "true" if includes_kernel else "false"),
        ("summary", clean(summary)),
        ("notes", clean(notes)),
    ]

    canonical_lines = [f"{k}={v}" for k, v in fields]
    canonical_text = "\n".join(canonical_lines) + "\n"

    out_lines = [
        "# Artan OS Signed System Update Manifest",
        *canonical_lines,
    ]
    pub_hex = ""
    sig_hex = ""
    if signing_seed is not None:
        digest = hashlib.sha256(MANIFEST_DOMAIN_TAG + canonical_text.encode("utf-8")).digest()
        pub, sig = ed25519_sign_pair(signing_seed, digest)
        pub_hex = pub.hex()
        sig_hex = sig.hex()
        out_lines.append(f"pubkey={pub_hex}")
        out_lines.append(f"sig={sig_hex}")

    manifest_text = "\n".join(out_lines) + "\n"
    meta_json = {
        "version": clean(version),
        "min_version": clean(min_version),
        "channel": clean(channel).lower() or "stable",
        "released_at": clean(rel_date),
        "package_url": clean(package_url),
        "package_size": package_size,
        "package_sha256": clean(package_sha256).lower(),
        "includes_kernel": bool(includes_kernel),
        "summary": clean(summary),
        "notes": clean(notes),
        "signed": signing_seed is not None,
        "pubkey": pub_hex,
    }
    return manifest_text, meta_json


def write_release_bundle(
    *,
    out_dir: PathLike,
    channel: str,
    version: str,
    min_version: str,
    summary: str,
    notes: str,
    entries: Sequence[UpdateEntrySpec],
    signing_seed: Optional[bytes] = DEFAULT_SIGNING_SEED,
    package_url_prefix: Optional[str] = None,
    package_url_override: Optional[str] = None,
    flat_url_prefix: bool = False,
) -> dict:
    """Packs ``artan-os-<version>.artupd``, ``manifest.cfg``, and ``release.json`` under ``<out_dir>/<channel>/``."""
    ch = channel.strip().lower() or "stable"
    ch_dir = Path(out_dir) / ch
    ch_dir.mkdir(parents=True, exist_ok=True)
    pkg_name = f"artan-os-{version.strip()}.artupd"
    pkg_path = ch_dir / pkg_name

    _, raw_bytes, sha_hex = pack_artupd(
        target_version=version,
        min_version=min_version,
        channel=ch,
        summary=summary,
        entries=entries,
        output_path=pkg_path,
        signing_seed=signing_seed,
    )

    includes_kernel = any(e.target_vol == VOL_EFI_ESP for e in entries)
    if package_url_override and package_url_override.strip():
        pkg_url = package_url_override.strip()
    elif package_url_prefix:
        if flat_url_prefix:
            pkg_url = f"{package_url_prefix.rstrip('/')}/{pkg_name}"
        else:
            pkg_url = f"{package_url_prefix.rstrip('/')}/{ch}/{pkg_name}"
    else:
        pkg_url = f"/v1/updates/packages/{ch}/{pkg_name}"

    manifest_text, meta_json = generate_signed_manifest(
        version=version,
        min_version=min_version,
        channel=ch,
        package_url=pkg_url,
        package_size=len(raw_bytes),
        package_sha256=sha_hex,
        includes_kernel=includes_kernel,
        summary=summary,
        notes=notes,
        signing_seed=signing_seed,
    )
    (ch_dir / "manifest.cfg").write_text(manifest_text, encoding="utf-8", newline="\n")
    (ch_dir / "release.json").write_text(
        json.dumps(meta_json, indent=2) + "\n", encoding="utf-8", newline="\n"
    )
    return {
        "package_path": str(pkg_path),
        "manifest_path": str(ch_dir / "manifest.cfg"),
        "release_json_path": str(ch_dir / "release.json"),
        "package_size": len(raw_bytes),
        "package_sha256": sha_hex,
        "includes_kernel": includes_kernel,
    }
