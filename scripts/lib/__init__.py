"""Zero-dependency pure-Python binary packagers for Artan OS.

Provides byte-compatible equivalents to the Windows .NET helpers under
``scripts/dotnet/`` so Artan OS builds identically on Windows, Linux, and macOS
with Python 3 standard library only:

- ``artapp_packer``: Single-file CRC32-verified ``*.artapp`` v1 & installer builder.
- ``fat_disk``: 64 MiB MBR + VFAT LFN FAT16 disk image builder & state preserver.
- ``iso_builder``: ECMA-119 ISO9660 + El Torito UEFI (``0xEF``) Live ISO builder.
"""

from . import artapp_packer, fat_disk, iso_builder

__all__ = ["artapp_packer", "fat_disk", "iso_builder"]
