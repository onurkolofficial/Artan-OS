"""Zero-dependency pure-Python binary packagers and tooling libraries for Artan OS.

Provides byte-compatible equivalents to the Windows .NET helpers under
``scripts/dotnet/`` so Artan OS builds identically on Windows, Linux, and macOS
with Python 3 standard library only:

- ``afs_disk``: 256 MiB Hybrid UEFI ESP + Native AFS + Hidden Recovery builder & preserver.
- ``artapp_packer``: Single-file CRC32 + Ed25519 ``*.artapp`` & installer builder.
- ``artdrv_packer``: Single-file CRC32 + Ed25519 ``*.artdrv`` modular driver builder.
- ``artupd_packer``: Signed ``*.artupd`` OTA package & ``manifest.cfg`` builder.
- ``fat_disk``: 64 MiB MBR + VFAT LFN FAT16 disk image builder & state preserver.
- ``github_repo``: Static GitHub Pages Store & OTA catalog validator/generator.
- ``iso_builder``: ECMA-119 ISO9660 + El Torito UEFI (``0xEF``) Live ISO builder.
- ``new_app``: Standalone Artan MVC application template generator.
- ``generate_app_icons`` (lazy-loaded): Pillow-based squircle app icon generator.
"""

from __future__ import annotations

import importlib
from types import ModuleType

from . import (
    afs_disk,
    artapp_packer,
    artdrv_packer,
    artupd_packer,
    fat_disk,
    github_repo,
    iso_builder,
    new_app,
)

__all__ = [
    "afs_disk",
    "artapp_packer",
    "artdrv_packer",
    "artupd_packer",
    "fat_disk",
    "github_repo",
    "iso_builder",
    "new_app",
]


def __getattr__(name: str) -> ModuleType:
    if name == "generate_app_icons":
        return importlib.import_module(".generate_app_icons", __name__)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
