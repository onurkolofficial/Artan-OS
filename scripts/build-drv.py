#!/usr/bin/env python3
"""Cross-platform standalone driver builder & ``*.artdrv`` packager for Artan OS SDK.

Compiles a standalone Ring 3 driver crate (using ``sdk/libartan-drv``) against
``x86_64-unknown-none`` and packs its ``driver.manifest``, static ELF64 binary,
optional firmware blob, and optional config into a CRC32 + RFC 8032 Ed25519
signed ``*.artdrv`` v1 container.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
from typing import Dict, List, Optional, Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib import artdrv_packer  # noqa: E402

PS_FLAG_ALIASES: Dict[str, str] = {
    "-release": "--release",
    "-system": "--system",
    "-thirdparty": "--third-party",
    "-firmware": "--firmware",
    "-config": "--config",
    "-key": "--key",
    "-unsigned": "--unsigned",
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


def _detect_bin_name(full_drv_dir: Path, manifest_entry: str) -> str:
    if manifest_entry:
        return manifest_entry
    cargo_toml = full_drv_dir / "Cargo.toml"
    if cargo_toml.is_file():
        text = cargo_toml.read_text(encoding="utf-8-sig")
        # Prefer [[bin]] name = "..." if declared, otherwise [package] name = "...".
        bin_match = re.search(r"\[\[bin\]\][\s\S]*?^\s*name\s*=\s*\"([^\"]+)\"", text, re.MULTILINE)
        if bin_match:
            return bin_match.group(1).strip()
        pkg_match = re.search(r"\[package\][\s\S]*?^\s*name\s*=\s*\"([^\"]+)\"", text, re.MULTILINE)
        if pkg_match:
            return pkg_match.group(1).strip()
    raise RuntimeError(f"Could not detect binary name from driver.manifest or Cargo.toml in {full_drv_dir}")


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="build-drv.py",
        description="Build and pack a standalone Artan OS driver crate into a signed *.artdrv package.",
    )
    parser.add_argument("drv_dir", help="Path to driver directory containing driver.manifest & Cargo.toml.")
    parser.add_argument("--release", action="store_true", help="Compile with Release LTO optimizations.")
    parser.add_argument("--system", action="store_true", help="Mark driver as an official System driver.")
    parser.add_argument("--third-party", action="store_true", help="Mark driver as a 3rd-party vendor driver.")
    parser.add_argument("--firmware", default="", help="Optional firmware binary file to embed.")
    parser.add_argument("--config", default="", help="Optional default config file to embed.")
    parser.add_argument("--key", default="", help="Optional 64-hex-char (32-byte) Ed25519 vendor signing seed.")
    parser.add_argument("--unsigned", action="store_true", help="Emit an unsigned .artdrv (dev/testing only).")
    parser.add_argument("--out-dir", default="", help="Output directory (default: build/drivers).")
    return parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))


def main(argv: Optional[Sequence[str]] = None) -> int:
    _ensure_cargo_path()
    args = parse_args(argv)

    try:
        drv_path = Path(args.drv_dir)
        full_drv_dir = drv_path if drv_path.is_absolute() else (ROOT_DIR / drv_path)
        manifest_path = full_drv_dir / "driver.manifest"
        if not manifest_path.is_file():
            raise RuntimeError(f"driver.manifest not found in {full_drv_dir}")

        profile = "release" if args.release else "debug"
        target_dir = ROOT_DIR / "target" / "user"

        _log(f"[Artan Driver SDK] Compiling {args.drv_dir} ({profile})...", "cyan")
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
        res = subprocess.run(cmd, cwd=str(full_drv_dir))
        if res.returncode != 0:
            raise RuntimeError(f"Cargo build failed for {args.drv_dir}")

        drv_id = ""
        entry_bin = ""
        manifest_fw = ""
        manifest_cfg = ""
        for line in manifest_path.read_text(encoding="utf-8-sig").splitlines():
            t = line.strip()
            if t.startswith("id="):
                drv_id = t[3:].strip()
            elif t.startswith("entry="):
                entry_bin = t[6:].strip()
            elif t.startswith("firmware="):
                manifest_fw = t[9:].strip()
            elif t.startswith("config="):
                manifest_cfg = t[7:].strip()

        bin_name = _detect_bin_name(full_drv_dir, entry_bin)
        elf_path = target_dir / "x86_64-unknown-none" / profile / bin_name
        if not elf_path.is_file():
            raise RuntimeError(f"Compiled driver ELF64 binary not found at {elf_path}")

        fw_path: Optional[Path] = None
        if args.firmware:
            p = Path(args.firmware)
            fw_path = p if p.is_absolute() else (full_drv_dir / p if (full_drv_dir / p).is_file() else ROOT_DIR / p)
        elif manifest_fw:
            fw_path = full_drv_dir / manifest_fw
        else:
            assets_dir = full_drv_dir / "assets"
            if assets_dir.is_dir():
                fw_cands = sorted(assets_dir.glob("*.fw"))
                if len(fw_cands) == 1:
                    fw_path = fw_cands[0]
        if fw_path is not None and not fw_path.is_file():
            raise RuntimeError(f"Firmware blob not found: {fw_path}")

        cfg_path: Optional[Path] = None
        if args.config:
            p = Path(args.config)
            cfg_path = p if p.is_absolute() else (full_drv_dir / p if (full_drv_dir / p).is_file() else ROOT_DIR / p)
        elif manifest_cfg:
            cfg_path = full_drv_dir / manifest_cfg
        elif (full_drv_dir / "config.cfg").is_file():
            cfg_path = full_drv_dir / "config.cfg"
        if cfg_path is not None and not cfg_path.is_file():
            raise RuntimeError(f"Config blob not found: {cfg_path}")

        if args.system and args.third_party:
            raise RuntimeError("Cannot pass both --system and --third-party.")
        if args.system:
            is_system = True
        elif args.third_party:
            is_system = False
        else:
            is_system = drv_id.lower().startswith("artan.")

        signing_seed: Optional[bytes]
        if args.unsigned:
            signing_seed = None
        elif args.key:
            key_hex = args.key.strip()
            if len(key_hex) != 64:
                raise RuntimeError("--key must be exactly 64 hex characters (32-byte Ed25519 seed).")
            signing_seed = bytes.fromhex(key_hex)
        else:
            signing_seed = artdrv_packer.DEFAULT_SIGNING_SEED

        out_dir = Path(args.out_dir) if args.out_dir else (ROOT_DIR / "build" / "drivers")
        if not out_dir.is_absolute():
            out_dir = ROOT_DIR / out_dir
        out_file = out_dir / f"{bin_name}.artdrv"

        total_bytes = artdrv_packer.pack(
            manifest_path=manifest_path,
            elf_path=elf_path,
            out_path=out_file,
            firmware_path=fw_path,
            config_path=cfg_path,
            is_system=is_system,
            signing_seed=signing_seed,
        )
        tier = "System" if is_system else "3rd-Party"
        sig_tag = "Unsigned" if signing_seed is None else ("Custom-Ed25519" if args.key else "Artan-Ed25519")
        fw_tag = f" [+fw:{fw_path.name}]" if fw_path else ""
        _log(
            f"[Artan Driver SDK] Packed {out_file} ({total_bytes} B) [{tier} | {sig_tag}]{fw_tag}",
            "green",
        )
    except Exception as exc:
        _log(f"[Artan Driver SDK] ERROR: {exc}", "red")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
