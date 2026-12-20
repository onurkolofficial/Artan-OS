#!/usr/bin/env python3
"""Cross-platform single-app builder & ``*.artapp`` packager for Artan OS SDK.

Compiles a standalone Ring 3 application directory against ``x86_64-unknown-none``
and packs its manifest, ELF64 binary, optional PNG icon, and optional ``.artloc``
locales into a CRC32-verified ``*.artapp`` container (and optional Setup Installer).
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys
from typing import Dict, List, Optional, Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib import artapp_packer  # noqa: E402

PS_FLAG_ALIASES: Dict[str, str] = {
    "-release": "--release",
    "-installer": "--installer",
    "-outdir": "--out-dir",
    "-help": "--help",
    "-?": "--help",
}

_USE_COLOR = sys.stdout.isatty() and os.environ.get("NO_COLOR") is None


def _log(msg: str, color: str = "") -> None:
    if _USE_COLOR and color:
        codes = {"cyan": "\033[36m", "green": "\033[32m", "red": "\033[31m"}
        prefix = codes.get(color, "")
        if prefix:
            print(f"{prefix}{msg}\033[0m", flush=True)
            return
    print(msg, flush=True)


def _normalize_argv(argv: Sequence[str]) -> List[str]:
    out: List[str] = []
    for arg in argv:
        mapped = PS_FLAG_ALIASES.get(arg.lower())
        out.append(mapped if mapped is not None else arg)
    return out


def _ensure_cargo_path() -> None:
    cargo_bin = str(Path.home() / ".cargo" / "bin")
    path_entries = os.environ.get("PATH", "").split(os.pathsep)
    if Path(cargo_bin).is_dir() and cargo_bin not in path_entries:
        os.environ["PATH"] = os.pathsep.join([cargo_bin] + path_entries)


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="build-app.py",
        description="Build and pack a standalone Artan OS Ring 3 application directory into *.artapp.",
    )
    parser.add_argument("app_dir", help="Path to application directory containing app.manifest (e.g. apps/artan_calculator).")
    parser.add_argument("--release", action="store_true", help="Compile with Release optimizations.")
    parser.add_argument("--installer", action="store_true", help="Also emit a self-contained *-setup.artapp installer.")
    parser.add_argument("--out-dir", default="", help="Output directory (default: build/apps).")
    return parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))


def main(argv: Optional[Sequence[str]] = None) -> int:
    _ensure_cargo_path()
    args = parse_args(argv)

    try:
        app_path = Path(args.app_dir)
        full_app_dir = app_path if app_path.is_absolute() else (ROOT_DIR / app_path)
        manifest_path = full_app_dir / "app.manifest"
        if not manifest_path.is_file():
            raise RuntimeError(f"app.manifest not found in {full_app_dir}")

        profile = "release" if args.release else "debug"
        target_dir = ROOT_DIR / "target" / "user"

        _log(f"[Artan SDK] Compiling {args.app_dir} ({profile})...", "cyan")
        cmd = [
            "cargo",
            "build",
            "--target",
            "x86_64-unknown-none",
            "--target-dir",
            str(target_dir),
        ]
        if args.release:
            cmd.append("--release")
        res = subprocess.run(cmd, cwd=str(full_app_dir))
        if res.returncode != 0:
            raise RuntimeError(f"Cargo build failed for {args.app_dir}")

        entry_bin = ""
        icon_rel = ""
        for line in manifest_path.read_text(encoding="utf-8-sig").splitlines():
            t = line.strip()
            if t.startswith("entry="):
                entry_bin = t[6:].strip()
            elif t.startswith("icon="):
                icon_rel = t[5:].strip()
        if not entry_bin:
            raise RuntimeError(f"Missing 'entry=' key in {manifest_path}")

        elf_path = target_dir / "x86_64-unknown-none" / profile / entry_bin
        if not elf_path.is_file():
            raise RuntimeError(f"Compiled ELF binary not found at {elf_path}")

        icon_path = (full_app_dir / icon_rel) if icon_rel else None
        if icon_path and not icon_path.is_file():
            icon_path = None
        locales_dir = full_app_dir / "locales"
        if not locales_dir.is_dir():
            locales_dir = None

        out_dir = Path(args.out_dir) if args.out_dir else (ROOT_DIR / "build" / "apps")
        if not out_dir.is_absolute():
            out_dir = ROOT_DIR / out_dir
        out_file = out_dir / f"{entry_bin}.artapp"

        total_bytes = artapp_packer.pack(
            manifest_path, elf_path, icon_path, locales_dir, out_file
        )
        loc_tag = " [+locales]" if locales_dir else ""
        _log(f"[Artan SDK] Packed {out_file} ({total_bytes} B){loc_tag}", "green")

        if args.installer:
            setup_file = out_dir / f"{entry_bin}-setup.artapp"
            setup_bytes = artapp_packer.pack_installer(
                manifest_path, out_file, icon_path, setup_file
            )
            _log(
                f"[Artan SDK] Packed Setup Installer {setup_file} ({setup_bytes} B)",
                "cyan",
            )
    except Exception as exc:
        _log(f"[Artan SDK] ERROR: {exc}", "red")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
