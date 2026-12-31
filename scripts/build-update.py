#!/usr/bin/env python3
"""Builds an Ed25519-signed Artan OS ``*.artupd`` OTA package + ``manifest.cfg`` release bundle.

Examples:
    python scripts/build-update.py --version 1.0.0.2702 --summary "Security Patch" \\
        --add-file /System/Languages/tr-TR.artloc=assets/Languages/tr-TR.artloc

    python scripts/build-update.py --version 1.0.0.2702 --from-build \\
        --summary "Artan OS Cumulative Update" --github-release-tag os-v1.0.0.2702 \\
        --out-dir store/updates
"""

from __future__ import annotations

import argparse
from pathlib import Path
import sys
from typing import Dict, List, Optional, Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib.artapp_packer import DEFAULT_SIGNING_SEED  # noqa: E402
from lib.artupd_packer import (  # noqa: E402
    ACTION_DELETE_FILE,
    ACTION_WRITE_FILE,
    UpdateEntrySpec,
    VOL_EFI_ESP,
    VOL_ROOT_VFS,
    write_release_bundle,
)

PS_FLAG_ALIASES: Dict[str, str] = {
    "-version": "--version",
    "-minversion": "--min-version",
    "-channel": "--channel",
    "-summary": "--summary",
    "-notes": "--notes",
    "-addfile": "--add-file",
    "-addefi": "--add-efi",
    "-deletefile": "--delete-file",
    "-frombuild": "--from-build",
    "-includekernel": "--include-kernel",
    "-packageurlprefix": "--package-url-prefix",
    "-packageurl": "--package-url",
    "-githubreleasetag": "--github-release-tag",
    "-githubrepo": "--github-repo",
    "-key": "--key",
    "-unsigned": "--unsigned",
    "-outdir": "--out-dir",
    "-help": "--help",
    "-?": "--help",
}


def _normalize_argv(argv: Sequence[str]) -> List[str]:
    out: List[str] = []
    for arg in argv:
        mapped = PS_FLAG_ALIASES.get(arg.lower())
        out.append(mapped if mapped is not None else arg)
    return out


def _parse_mapping(raw: str) -> tuple[str, Path]:
    if "=" not in raw:
        raise ValueError(f"Expected <dest_path>=<local_file>, got: {raw!r}")
    dest, local = raw.split("=", 1)
    p = Path(local.strip())
    if not p.is_file():
        raise FileNotFoundError(f"Local source file not found: {p}")
    return dest.strip(), p


def _collect_from_build(include_kernel: bool) -> List[UpdateEntrySpec]:
    entries: List[UpdateEntrySpec] = []
    build_dir = REPO_ROOT / "build"

    apps_dir = build_dir / "apps"
    if apps_dir.is_dir():
        for app_file in sorted(apps_dir.glob("*.artapp")):
            entries.append(
                UpdateEntrySpec(
                    action=ACTION_WRITE_FILE,
                    target_vol=VOL_ROOT_VFS,
                    dest_path=f"/System/Apps/{app_file.name}",
                    payload=app_file.read_bytes(),
                )
            )

    drvs_dir = build_dir / "drivers"
    if drvs_dir.is_dir():
        for drv_file in sorted(drvs_dir.glob("*.artdrv")):
            entries.append(
                UpdateEntrySpec(
                    action=ACTION_WRITE_FILE,
                    target_vol=VOL_ROOT_VFS,
                    dest_path=f"/System/Drivers/{drv_file.name}",
                    payload=drv_file.read_bytes(),
                )
            )

    lang_dir = REPO_ROOT / "assets" / "Languages"
    if lang_dir.is_dir():
        for loc_file in sorted(lang_dir.glob("*.artloc")):
            entries.append(
                UpdateEntrySpec(
                    action=ACTION_WRITE_FILE,
                    target_vol=VOL_ROOT_VFS,
                    dest_path=f"/System/Languages/{loc_file.name}",
                    payload=loc_file.read_bytes(),
                )
            )

    roots_ca = REPO_ROOT / "assets" / "Security" / "roots.ca"
    if roots_ca.is_file():
        entries.append(
            UpdateEntrySpec(
                action=ACTION_WRITE_FILE,
                target_vol=VOL_ROOT_VFS,
                dest_path="/System/Security/roots.ca",
                payload=roots_ca.read_bytes(),
            )
        )

    if include_kernel:
        for profile in ("release", "debug"):
            k_elf = REPO_ROOT / "target" / "x86_64-unknown-none" / profile / "artan-kernel"
            if k_elf.is_file():
                entries.append(
                    UpdateEntrySpec(
                        action=ACTION_WRITE_FILE,
                        target_vol=VOL_EFI_ESP,
                        dest_path="Boot/kernel.elf",
                        payload=k_elf.read_bytes(),
                    )
                )
                break
        for profile in ("release", "debug"):
            efi = REPO_ROOT / "target" / "x86_64-unknown-uefi" / profile / "artan-boot.efi"
            if efi.is_file():
                entries.append(
                    UpdateEntrySpec(
                        action=ACTION_WRITE_FILE,
                        target_vol=VOL_EFI_ESP,
                        dest_path="EFI/BOOT/BOOTX64.EFI",
                        payload=efi.read_bytes(),
                    )
                )
                break

    return entries


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Build an Ed25519-signed Artan OS .artupd OTA package and manifest."
    )
    parser.add_argument("--version", required=True, help="Target Artan OS version (e.g. 1.0.0.2702).")
    parser.add_argument("--min-version", default="1.0.0.2701", help="Minimum compatible OS version.")
    parser.add_argument("--channel", choices=("stable", "beta"), default="stable", help="Release channel.")
    parser.add_argument("--summary", default="Artan OS System Update", help="Short release summary (<=48B).")
    parser.add_argument("--notes", default="Includes system stability and security updates.", help="Release notes.")
    parser.add_argument(
        "--add-file",
        action="append",
        default=[],
        metavar="VFS_PATH=LOCAL_FILE",
        help="Add a ROOT_VFS file (/System/..., /Boot/..., /Data/System/...).",
    )
    parser.add_argument(
        "--add-efi",
        action="append",
        default=[],
        metavar="EFI_REL=LOCAL_FILE",
        help="Add an ARTAN_EFI file (Boot/... or EFI/BOOT/...).",
    )
    parser.add_argument(
        "--delete-file",
        action="append",
        default=[],
        metavar="VFS_PATH",
        help="Schedule removal of a file under /System/, /Boot/, or /Data/System/.",
    )
    parser.add_argument(
        "--from-build",
        action="store_true",
        help="Collect built .artapp, .artdrv, .artloc, and roots.ca from the workspace.",
    )
    parser.add_argument(
        "--include-kernel",
        action="store_true",
        help="When --from-build is set, also bundle Boot/kernel.elf and EFI/BOOT/BOOTX64.EFI.",
    )
    parser.add_argument(
        "--package-url-prefix",
        default="",
        help="Optional external CDN/R2/GCS base URL for package_url inside manifest.cfg.",
    )
    parser.add_argument(
        "--package-url",
        default="",
        help="Exact package_url to embed inside the signed manifest.cfg (overrides --package-url-prefix).",
    )
    parser.add_argument(
        "--github-release-tag",
        default="",
        help="GitHub Release tag (e.g. os-v1.0.0.2702) to emit a flat GitHub Releases download URL.",
    )
    parser.add_argument(
        "--github-repo",
        default="onurkolofficial/Artan-OS",
        help="GitHub owner/repo used with --github-release-tag (default: onurkolofficial/Artan-OS).",
    )
    parser.add_argument("--key", default="", help="Optional 64-hex Ed25519 signing seed.")
    parser.add_argument("--unsigned", action="store_true", help="Emit an unsigned package (testing only).")
    parser.add_argument(
        "--out-dir",
        default=str(REPO_ROOT / "store" / "updates"),
        help="Output updates directory.",
    )
    args = parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))

    entries: List[UpdateEntrySpec] = []
    if args.from_build:
        entries.extend(_collect_from_build(args.include_kernel))

    for spec in args.add_file:
        dest, src = _parse_mapping(spec)
        entries.append(
            UpdateEntrySpec(
                action=ACTION_WRITE_FILE,
                target_vol=VOL_ROOT_VFS,
                dest_path=dest,
                payload=src.read_bytes(),
            )
        )

    for spec in args.add_efi:
        dest, src = _parse_mapping(spec)
        entries.append(
            UpdateEntrySpec(
                action=ACTION_WRITE_FILE,
                target_vol=VOL_EFI_ESP,
                dest_path=dest,
                payload=src.read_bytes(),
            )
        )

    for del_path in args.delete_file:
        entries.append(
            UpdateEntrySpec(
                action=ACTION_DELETE_FILE,
                target_vol=VOL_ROOT_VFS,
                dest_path=del_path.strip(),
            )
        )

    if not entries:
        print("ERROR: No entries specified. Use --add-file, --add-efi, --delete-file, or --from-build.", file=sys.stderr)
        return 1

    signing_seed: Optional[bytes]
    if args.unsigned:
        signing_seed = None
    elif args.key.strip():
        kh = args.key.strip()
        if len(kh) != 64:
            print("ERROR: --key must be exactly 64 hex characters (32-byte Ed25519 seed).", file=sys.stderr)
            return 1
        signing_seed = bytes.fromhex(kh)
    else:
        signing_seed = DEFAULT_SIGNING_SEED

    package_url_override: Optional[str] = args.package_url.strip() or None
    if not package_url_override and args.github_release_tag.strip():
        repo = args.github_repo.strip().strip("/")
        tag = args.github_release_tag.strip()
        pkg_name = f"artan-os-{args.version.strip()}.artupd"
        package_url_override = f"https://github.com/{repo}/releases/download/{tag}/{pkg_name}"

    info = write_release_bundle(
        out_dir=args.out_dir,
        channel=args.channel,
        version=args.version,
        min_version=args.min_version,
        summary=args.summary,
        notes=args.notes,
        entries=entries,
        signing_seed=signing_seed,
        package_url_prefix=args.package_url_prefix.strip() or None,
        package_url_override=package_url_override,
    )
    sig_label = "Unsigned" if signing_seed is None else ("Custom-Ed25519" if args.key.strip() else "Artan-Official-Ed25519")
    print(f"[ARTUPD] Built {info['package_path']} ({info['package_size']} bytes, {len(entries)} entries, {sig_label})")
    print(f"[ARTUPD] SHA-256 : {info['package_sha256']}")
    print(f"[ARTUPD] Manifest: {info['manifest_path']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
