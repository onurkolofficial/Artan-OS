#!/usr/bin/env python3
"""Cross-platform build, disk/ISO packager, and QEMU runner for Artan OS.

Builds the UEFI bootloader (``artan-boot``), 64-bit higher-half kernel
(``artan-kernel``), all standalone Ring 3 ``*.artapp`` GUI/CLI packages, the
persistent 64 MiB MBR+FAT16 disk image (``build/artan-disk.img``), and
optionally the bootable UEFI Live ISO (``build/artan-os.iso``) and QEMU launch.

Runs identically on Windows, Linux, and macOS using Python 3 stdlib only.
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from typing import Dict, List, Optional, Sequence, Tuple

SCRIPT_DIR = Path(__file__).resolve().parent
ROOT_DIR = SCRIPT_DIR.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from lib import afs_disk, artapp_packer, artdrv_packer, fat_disk, iso_builder  # noqa: E402

STANDALONE_DRIVERS: Sequence[Tuple[str, str, str, str, bool]] = (
    ("drivers/artan_drv_telemetry", "sys_telemetry", "System/Drivers/sys_telemetry.artdrv", "assets/telemetry.fw", True),
    ("drivers/artan_drv_bluetooth", "bluetooth", "System/Drivers/bluetooth.artdrv", "", True),
    ("drivers/artan_drv_battery", "battery", "System/Drivers/battery.artdrv", "", True),
    ("drivers/artan_drv_gpu", "gpu", "System/Drivers/gpu.artdrv", "", True),
    ("drivers/artan_drv_display", "display_modeset", "System/Drivers/display_modeset.artdrv", "", True),
    ("drivers/artan_drv_audio", "audio_hda", "System/Drivers/audio_hda.artdrv", "", True),
    ("drivers/artan_drv_net_e1000", "net_e1000", "System/Drivers/net_e1000.artdrv", "", True),
    ("drivers/artan_drv_net_virtio", "net_virtio", "System/Drivers/net_virtio.artdrv", "", True),
    ("drivers/artan_drv_net_rtl81xx", "net_rtl81xx", "System/Drivers/net_rtl81xx.artdrv", "", True),
    ("drivers/artan_drv_usb_xhci", "usb_xhci", "System/Drivers/usb_xhci.artdrv", "", True),
    ("drivers/artan_drv_camera", "camera_uvc", "System/Drivers/camera_uvc.artdrv", "", True),
    ("drivers/artan_drv_vgpu_probe", "sample_vendor_gpu", "Artan/Drivers/sample_vendor_gpu.artdrv", "", False),
)

STANDALONE_APPS: Sequence[Tuple[str, str, str]] = (
    ("apps/artan_calculator", "calculator", "System/Apps/calculator.artapp"),
    ("apps/artan_guide", "uikit", "System/Apps/uikit.artapp"),
    ("apps/artan_monitor", "monitor", "System/Apps/monitor.artapp"),
    ("apps/artan_devices", "devices", "System/Apps/devices.artapp"),
    ("apps/artan_filemanager", "filemanager", "System/Apps/filemanager.artapp"),
    ("apps/artan_settings", "settings", "System/Apps/settings.artapp"),
    ("apps/artan_terminal", "terminal", "System/Apps/terminal.artapp"),
    ("apps/artan_installer", "installer", "System/Apps/installer.artapp"),
    ("apps/artan_store", "store", "System/Apps/store.artapp"),
    ("apps/artan_capture", "capture", "System/Apps/capture.artapp"),
    ("apps/artan_notepad", "notepad", "System/Apps/notepad.artapp"),
    ("apps/artan_photos", "photos", "System/Apps/photos.artapp"),
    ("apps/artan_clock", "clock", "System/Apps/clock.artapp"),
    ("apps/artan_video", "video", "System/Apps/video.artapp"),
    ("apps/artan_camera", "camera", "System/Apps/camera.artapp"),
    ("apps/artan_media", "media", "System/Apps/media.artapp"),
    ("apps/artan_archive", "archive", "System/Apps/archive.artapp"),
    ("apps/artan_desktop", "desktop", "System/Apps/desktop.artapp"),
    ("apps/artan_shell", "shell", "System/Apps/shell.artapp"),
    ("apps/artan_crashtest", "crashtest", "Artan/Apps/crashtest.artapp"),
)

ARTAN_DIRS: Sequence[str] = (
    "EFI/BOOT",
    "Boot",
    "Artan/Users",
    "Artan/Users/artan/Desktop",
    "Artan/Users/artan/Documents",
    "Artan/Users/artan/Downloads",
    "Artan/Users/artan/Music",
    "Artan/Users/artan/Pictures",
    "Artan/Users/artan/Scripts",
    "Artan/Users/artan/Videos",
    "Artan/Users/guest/Desktop",
    "Artan/Users/guest/Documents",
    "Artan/Users/guest/Downloads",
    "Artan/Users/guest/Music",
    "Artan/Users/guest/Pictures",
    "Artan/Users/guest/Scripts",
    "Artan/Users/guest/Videos",
    "Artan/Apps",
    "Artan/Drivers",
    "Data/Apps",
    "Data/Logs/System",
    "Data/System",
    "Data/Temp",
    "System/ui/Themes",
    "System/ui/Icons",
    "System/ui/Cursors",
    "System/ui/Images",
    "System/ui/Wallpapers",
    "System/Apps",
    "System/Drivers",
    "System/Fonts",
    "System/Languages",
    "System/Scripts",
    "System/Security",
    "System/Logs",
)

PRESERVE_SUBTREES: Sequence[str] = (
    "Artan/Users",
    "Data/Apps",
    "Data/Artan",
    "Data/Logs",
    "Data/System",
    "System/Logs",
)

# Maps PowerShell-style flags to GNU-style flags so CMD/PS users can mix styles freely.
PS_FLAG_ALIASES: Dict[str, str] = {
    "-release": "--release",
    "-run": "--run",
    "-resetdisk": "--reset-disk",
    "-bootonly": "--boot-only",
    "-iso": "--iso",
    "-softwaretcg": "--software-tcg",
    "-memory": "--memory",
    "-cpus": "--cpus",
    "-display": "--display",
    "-ovmf": "--ovmf",
    "-help": "--help",
    "-?": "--help",
}

_USE_COLOR = sys.stdout.isatty() and os.environ.get("NO_COLOR") is None


def _log(msg: str, color: str = "") -> None:
    if _USE_COLOR and color:
        codes = {"cyan": "\033[36m", "green": "\033[32m", "magenta": "\033[35m", "red": "\033[31m"}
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


def _ensure_tool_paths() -> None:
    path_entries = os.environ.get("PATH", "").split(os.pathsep)
    extra: List[Path] = [Path.home() / ".cargo" / "bin"]
    if os.name == "nt":
        extra.append(Path(r"C:\Program Files\qemu"))
    elif platform.system() == "Darwin":
        extra.extend([Path("/opt/homebrew/bin"), Path("/usr/local/bin")])

    added = [str(p) for p in extra if p.is_dir() and str(p) not in path_entries]
    if added:
        os.environ["PATH"] = os.pathsep.join(added + path_entries)


def _write_lf_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.replace("\r\n", "\n").encode("utf-8"))


def _cargo_build(
    label: str,
    work_dir: Path,
    target_triple: str,
    target_out_dir: Path,
    release: bool,
    package: str = "",
) -> None:
    profile = "release" if release else "debug"
    _log(f"[Artan OS] Building {label} ({target_triple}, {profile})...", "cyan")
    cmd = [
        "cargo",
        "build",
        "--target",
        target_triple,
        "--target-dir",
        str(target_out_dir),
    ]
    if package:
        cmd.extend(["-p", package])
    if release:
        cmd.append("--release")

    res = subprocess.run(cmd, cwd=str(work_dir))
    if res.returncode != 0:
        raise RuntimeError(f"Build failed for {label}.")


def _migrate_preserved_layout(esp_root: Path) -> None:
    legacy_artan = esp_root / "Data" / "Artan"
    if legacy_artan.is_dir():
        legacy_apps = legacy_artan / "apps"
        if legacy_apps.is_dir():
            for f in legacy_apps.iterdir():
                if not f.is_file():
                    continue
                if f.suffix.lower() == ".cfg":
                    dst = esp_root / "Data" / "Apps" / f.stem / "settings.cfg"
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    if not dst.exists():
                        shutil.copy2(f, dst)
                elif f.name.lower() == "calculator.history":
                    dst = esp_root / "Data" / "Apps" / "artan.calculator" / "history.dat"
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    if not dst.exists():
                        shutil.copy2(f, dst)

        for f in legacy_artan.glob("*.state"):
            if not f.is_file():
                continue
            stem = f.stem.lower()
            if stem == "explorer":
                continue
            if stem == "filemanager":
                app_id = "artan.filemanager"
            elif stem == "terminal":
                app_id = "artan.terminal"
            elif stem.startswith("artan."):
                app_id = stem
            else:
                app_id = f"artan.{stem}"
            dst = esp_root / "Data" / "Apps" / app_id / f.name
            dst.parent.mkdir(parents=True, exist_ok=True)
            if not dst.exists():
                shutil.copy2(f, dst)

        legacy_icons = legacy_artan / "desktop_icons.cfg"
        new_icons = esp_root / "Data" / "System" / "desktop_icons.cfg"
        if legacy_icons.is_file() and not new_icons.exists():
            shutil.copy2(legacy_icons, new_icons)

        shutil.rmtree(legacy_artan, ignore_errors=True)

    sys_logs = esp_root / "Data" / "Logs" / "System"
    sys_logs.mkdir(parents=True, exist_ok=True)
    legacy_crashes = esp_root / "Data" / "Logs" / "crashes"
    if legacy_crashes.is_dir():
        for f in legacy_crashes.iterdir():
            if f.is_file():
                dst = sys_logs / f.name
                if not dst.exists():
                    shutil.move(str(f), str(dst))
        shutil.rmtree(legacy_crashes, ignore_errors=True)

    legacy_upd = esp_root / "Data" / "Logs" / "last_update.log"
    if legacy_upd.is_file():
        dst = sys_logs / "last_update.log"
        if not dst.exists():
            shutil.move(str(legacy_upd), str(dst))
        else:
            legacy_upd.unlink(missing_ok=True)

    users_root = esp_root / "Artan" / "Users"
    legacy_guest = users_root / "misafir"
    guest_dir = users_root / "guest"
    if legacy_guest.is_dir():
        guest_dir.mkdir(parents=True, exist_ok=True)
        for item in legacy_guest.iterdir():
            dst = guest_dir / item.name
            if not dst.exists():
                shutil.move(str(item), str(dst))
        shutil.rmtree(legacy_guest, ignore_errors=True)

    # Remove retired test installer & legacy user-app copies if preserved from an older disk.
    for retired in (
        "Artan/Users/calculator-setup.artapp",
        "Artan/Apps/calculator.artapp",
        "Artan/Apps/note.artapp",
    ):
        (esp_root / retired).unlink(missing_ok=True)

    for udir in users_root.iterdir():
        if not udir.is_dir():
            continue
        for sub in ("Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos"):
            (udir / sub).mkdir(parents=True, exist_ok=True)
        legacy_notes = udir / "Desktop" / "Notes.artcut"
        if legacy_notes.is_file():
            legacy_notes.unlink(missing_ok=True)
            new_notepad = udir / "Desktop" / "Notepad.artcut"
            if not new_notepad.exists():
                _write_lf_text(
                    new_notepad,
                    "[ArtCut]\nversion=1\nname=Notepad\nname_key=shortcut.notepad\n"
                    "kind=app\ntarget=/System/Apps/notepad.artapp\nicon=notes\ncol=1\nrow=0\n",
                )
        desktop_dir = udir / "Desktop"
        for cut in desktop_dir.glob("*.artcut"):
            if cut.is_file():
                text = cut.read_text(encoding="utf-8-sig")
                if "/Artan/Apps/calculator.artapp" in text:
                    _write_lf_text(
                        cut,
                        text.replace("/Artan/Apps/calculator.artapp", "/System/Apps/calculator.artapp"),
                    )

    autostart_cfg = esp_root / "Data" / "System" / "autostart.cfg"
    if autostart_cfg.is_file():
        as_text = autostart_cfg.read_text(encoding="utf-8-sig")
        if "/Artan/Apps/calculator.artapp" in as_text:
            _write_lf_text(
                autostart_cfg,
                as_text.replace("/Artan/Apps/calculator.artapp", "/System/Apps/calculator.artapp"),
            )

    users_cfg = esp_root / "Data" / "System" / "users.cfg"
    if users_cfg.is_file():
        raw_lines = users_cfg.read_text(encoding="utf-8-sig").splitlines()
        out_lines: List[str] = []
        seen: set[str] = set()
        for ln in raw_lines:
            t = ln.strip()
            if not t:
                continue
            parts = t.split(":")
            if len(parts) == 4:
                un, dn, p2, p3 = parts
                if un.lower() == "artan" and dn.lower() in ("artan yonetici", "artan yönetici"):
                    dn = "Artan Admin"
                elif un.lower() == "misafir":
                    un = "guest"
                    dn = "Guest User"
                elif dn.lower() in ("misafir kullanici", "misafir kullanıcı"):
                    dn = "Guest User"
                if un.lower() not in seen:
                    seen.add(un.lower())
                    out_lines.append(f"{un}:{dn}:{p2}:{p3}")
        if out_lines:
            _write_lf_text(users_cfg, "\n".join(out_lines) + "\n")


def _stage_and_build_images(args: argparse.Namespace, disk_img: Path, iso_img: Path) -> None:
    profile = "release" if args.release else "debug"
    main_target = ROOT_DIR / "target"
    user_target = ROOT_DIR / "target" / "user"

    # 1. Compile bootloader, kernel, standalone GUI apps, and CLI apps.
    _cargo_build("artan-boot", ROOT_DIR, "x86_64-unknown-uefi", main_target, args.release, "artan-boot")
    _cargo_build("artan-kernel", ROOT_DIR / "kernel", "x86_64-unknown-none", main_target, args.release)

    for rel_dir, bin_name, _ in STANDALONE_APPS:
        app_dir = ROOT_DIR / rel_dir
        if (app_dir / "Cargo.toml").is_file():
            _cargo_build(f"artan-{bin_name}", app_dir, "x86_64-unknown-none", user_target, args.release)

    for rel_dir, bin_name, _, _, _ in STANDALONE_DRIVERS:
        drv_dir = ROOT_DIR / rel_dir
        if (drv_dir / "Cargo.toml").is_file():
            _cargo_build(f"drv-{bin_name}", drv_dir, "x86_64-unknown-none", user_target, args.release)

    # 2. Clean and stage factory Artan OS directory structure inside `build/esp` (zero local test data).
    esp_root = ROOT_DIR / "build" / "esp"
    if esp_root.exists():
        shutil.rmtree(esp_root)
    for rel in ARTAN_DIRS:
        (esp_root / rel).mkdir(parents=True, exist_ok=True)

    # Stage UEFI bootloader & kernel.
    boot_efi = main_target / "x86_64-unknown-uefi" / profile / "artan-boot.efi"
    kernel_elf = main_target / "x86_64-unknown-none" / profile / "artan-kernel"
    shutil.copy2(boot_efi, esp_root / "EFI" / "BOOT" / "BOOTX64.EFI")
    shutil.copy2(kernel_elf, esp_root / "Boot" / "kernel.elf")

    # Pack Ring 3 standalone GUI `.artapp` packages.
    user_bin_dir = user_target / "x86_64-unknown-none" / profile
    for rel_dir, bin_name, dest_rel in STANDALONE_APPS:
        elf_path = user_bin_dir / bin_name
        if elf_path.is_file():
            app_dir = ROOT_DIR / rel_dir
            icon_path = app_dir / "assets" / "icon.png"
            locales_dir = app_dir / "locales"
            out_bytes = artapp_packer.pack(
                app_dir / "app.manifest",
                elf_path,
                icon_path if icon_path.is_file() else None,
                locales_dir if locales_dir.is_dir() else None,
                esp_root / dest_rel,
            )
            loc_tag = " [+locales]" if locales_dir.is_dir() else ""
            _log(f"[Artan OS] Packed /{dest_rel} ({out_bytes} B){loc_tag}", "green")

    # Pack Ring 3 modular `.artdrv` System & 3rd-Party drivers (CRC32 + Ed25519 signed).
    for rel_dir, bin_name, dest_rel, fw_rel, is_sys in STANDALONE_DRIVERS:
        elf_path = user_bin_dir / bin_name
        if elf_path.is_file():
            drv_dir = ROOT_DIR / rel_dir
            fw_path = (drv_dir / fw_rel) if fw_rel else None
            if fw_path and not fw_path.is_file():
                fw_path = None
            cfg_path = drv_dir / "config.cfg"
            if not cfg_path.is_file():
                cfg_path = None
            out_bytes = artdrv_packer.pack(
                drv_dir / "driver.manifest",
                elf_path,
                esp_root / dest_rel,
                firmware_path=fw_path,
                config_path=cfg_path,
                is_system=is_sys,
            )
            tier_tag = "System" if is_sys else "3rd-Party"
            fw_tag = f" [+fw:{fw_path.name}]" if fw_path else ""
            _log(f"[Artan OS] Packed /{dest_rel} ({out_bytes} B) [{tier_tag}]{fw_tag}", "green")

    # Stage branding images, wallpapers, SVG vector icon pack, fonts, and `.artloc` language packs.
    for src_rel, dst_rel in (
        ("assets/Images", "System/ui/Images"),
        ("assets/Wallpapers", "System/ui/Wallpapers"),
    ):
        src_dir = ROOT_DIR / src_rel
        if src_dir.is_dir():
            for f in src_dir.iterdir():
                if f.is_file():
                    shutil.copy2(f, esp_root / dst_rel / f.name)

    icons_dir = ROOT_DIR / "assets" / "Icons"
    if icons_dir.is_dir():
        icon_files = [f for f in icons_dir.iterdir() if f.is_file()]
        for f in icon_files:
            shutil.copy2(f, esp_root / "System" / "ui" / "Icons" / f.name)
        _log(
            f"[Artan OS] Staged {len(icon_files)} Artan Vector Pack icons into /System/ui/Icons",
            "cyan",
        )

    scripts_dir = ROOT_DIR / "assets" / "Scripts"
    if scripts_dir.is_dir():
        sc_files = [f for f in scripts_dir.iterdir() if f.is_file() and f.suffix.lower() == ".artsc"]
        for f in sc_files:
            shutil.copy2(f, esp_root / "System" / "Scripts" / f.name)
        _log(
            f"[Artan OS] Staged {len(sc_files)} system .artsc script(s) into /System/Scripts",
            "cyan",
        )

    for font_dir in (ROOT_DIR / "assets" / "Fonts", ROOT_DIR / "assets" / "Fonts" / "local"):
        if font_dir.is_dir():
            for f in font_dir.iterdir():
                if f.is_file() and (f.suffix.lower() == ".ttf" or f.name.upper() == "OFL.TXT"):
                    shutil.copy2(f, esp_root / "System" / "Fonts" / f.name)

    # Factory default Artan OS config, README, themes, drivers, and built-in font descriptors.
    default_user_readme = (
        "Artan OS Persistent Storage Layout\n"
        "- User Homes  : /Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures}\n"
        "- App Data    : /Data/Apps/<app.id>/*\n"
        "- App Logs    : /Data/Logs/<app.id>/log.txt\n"
        "- System Logs : /Data/Logs/System/crash*\n"
    )
    default_autostart_cfg = (
        "# Artan OS Autostart Applications Configuration\n"
        "# Format: enabled|disabled ; <package_path> ; <optional_args> ; <label>\n"
        "disabled;/System/Apps/terminal.artapp;;Terminal\n"
        "disabled;/System/Apps/monitor.artapp;;System Monitor\n"
        "disabled;/System/Apps/filemanager.artapp;;File Manager\n"
    )
    _write_lf_text(
        esp_root / "Boot" / "boot.cfg",
        "kernel=/Boot/kernel.elf\ngfx_mode=1280x720\nroot_layout=ArtanNative\nroot_fs=afs\npersistent_afs=true\n",
    )
    _write_lf_text(esp_root / "Artan" / "Users" / "ReadMe.txt", default_user_readme)
    _write_lf_text(esp_root / "Data" / "System" / "autostart.cfg", default_autostart_cfg)
    _write_lf_text(
        esp_root / "System" / "ui" / "Themes" / "artan-ui.cfg",
        "theme=Artan UI Dark\naccent=#1F6FEB\nsurface=#161B22\ncanvas=#0D1117\n",
    )
    pack_cfg = esp_root / "System" / "ui" / "Icons" / "artan-pack.cfg"
    if not pack_cfg.exists():
        _write_lf_text(
            pack_cfg,
            "pack=Artan UI Adaptive\nmode=theme-aware\nsizes=16,20,24,32\n",
        )
    _write_lf_text(
        esp_root / "System" / "ui" / "Cursors" / "default.cur",
        "cursor=arrow-12x18\nhotspot=0,0\n",
    )

    lang_dir = ROOT_DIR / "assets" / "Languages"
    if lang_dir.is_dir():
        lang_files = [f for f in lang_dir.iterdir() if f.is_file() and f.suffix.lower() == ".artloc"]
        for f in lang_files:
            shutil.copy2(f, esp_root / "System" / "Languages" / f.name)
        _log(
            f"[Artan OS] Staged {len(lang_files)} system .artloc language packs into /System/Languages",
            "cyan",
        )

    sec_dir = ROOT_DIR / "assets" / "Security"
    if sec_dir.is_dir():
        sec_files = [f for f in sec_dir.iterdir() if f.is_file()]
        for f in sec_files:
            shutil.copy2(f, esp_root / "System" / "Security" / f.name)
        _log(
            f"[Artan OS] Staged {len(sec_files)} security trust file(s) into /System/Security",
            "cyan",
        )

    # Build UEFI Live ISO BEFORE preserving local disk state so the ISO is always 100% factory-clean
    # (zero test logs, zero modified settings, zero local user artifacts).
    if args.iso:
        live_flag = esp_root / "Boot" / "live.flag"
        _write_lf_text(live_flag, "ARTAN_LIVE_ISO=1\n")
        try:
            staged_bytes = sum(f.stat().st_size for f in esp_root.rglob("*") if f.is_file())
            iso_fat_sectors = 61440 if staged_bytes <= int(27.5 * 1024 * 1024) else 129024
            efi_part = fat_disk.build_raw_fat16_partition(esp_root, iso_fat_sectors, "ARTAN_LIVE")
            iso_total = iso_builder.build_uefi_iso(efi_part, iso_img)
            iso_mib = round(iso_total / (1024 * 1024), 2)
            _log(
                f"[Artan OS] Built clean factory UEFI Live ISO at build/artan-os.iso "
                f"({iso_mib} MiB, zero runtime test data/logs)",
                "cyan",
            )
        finally:
            live_flag.unlink(missing_ok=True)

    # Stage factory-clean Hidden Recovery Partition (`ARTAN_RECOVERY`, 64 MiB AFS) BEFORE merging local state.
    recovery_root = ROOT_DIR / "build" / "esp_recovery"
    _write_lf_text(esp_root / "Artan" / "Users" / "ReadMe.txt", default_user_readme)
    if not args.uninstalled:
        _write_lf_text(esp_root / "Data" / "System" / "installed.cfg", "installed=true\nversion=1.0.0.2701\n")
    else:
        (esp_root / "Data" / "System" / "installed.cfg").unlink(missing_ok=True)
    factory_files, factory_bytes = afs_disk.stage_factory_recovery_dir(esp_root, recovery_root)
    preserved_snaps = 0
    if disk_img.is_file() and not args.reset_disk:
        preserved_snaps = afs_disk.preserve_recovery_snapshots(disk_img, recovery_root)

    # Preserve persistent user/data subtrees for local SATA disk (supports AFS and auto-migrates FAT16).
    preserved_count = 0
    if disk_img.is_file() and not args.reset_disk:
        preserved_count = afs_disk.preserve_subtrees(disk_img, esp_root, PRESERVE_SUBTREES)

    _migrate_preserved_layout(esp_root)
    _write_lf_text(esp_root / "Artan" / "Users" / "ReadMe.txt", default_user_readme)
    if not (esp_root / "Data" / "System" / "autostart.cfg").exists():
        _write_lf_text(esp_root / "Data" / "System" / "autostart.cfg", default_autostart_cfg)

    installed_cfg = esp_root / "Data" / "System" / "installed.cfg"
    if args.uninstalled:
        installed_cfg.unlink(missing_ok=True)
    else:
        _write_lf_text(installed_cfg, "installed=true\nversion=1.0.0.2701\n")

    # Stage minimal UEFI EFI System Partition (Part 1: FAT16) + Full AFS Root (Part 2: ARTAN_OS) + Hidden AFS Recovery (Part 3: ARTAN_RECOVERY).
    efi_root = ROOT_DIR / "build" / "esp_efi"
    if efi_root.exists():
        shutil.rmtree(efi_root)
    (efi_root / "EFI" / "BOOT").mkdir(parents=True, exist_ok=True)
    (efi_root / "Boot").mkdir(parents=True, exist_ok=True)
    shutil.copy2(esp_root / "EFI" / "BOOT" / "BOOTX64.EFI", efi_root / "EFI" / "BOOT" / "BOOTX64.EFI")
    shutil.copy2(esp_root / "Boot" / "kernel.elf", efi_root / "Boot" / "kernel.elf")
    boot_cfg_text = (esp_root / "Boot" / "boot.cfg").read_text(encoding="utf-8")
    _write_lf_text(efi_root / "Boot" / "boot.cfg", boot_cfg_text)

    if not args.uninstalled:
        _write_lf_text(efi_root / "Boot" / "installed.flag", "ARTAN_INSTALLED=1\n")

    afs_disk.build_hybrid_disk(efi_root, esp_root, disk_img, recovery_dir=recovery_root)
    _log(
        f"[Artan OS] Built persistent 256 MiB Hybrid UEFI+AFS+Recovery SATA image at build/artan-disk.img "
        f"(preserved {preserved_count} user/log, {preserved_snaps} recovery snapshot, {factory_files} factory files / {factory_bytes // 1024} KiB)",
        "green",
    )


def _find_ovmf(explicit: str) -> Path:
    if explicit:
        p = Path(explicit)
        if not p.is_file():
            raise RuntimeError(f"Specified OVMF firmware not found: {p}")
        return p

    sys_name = platform.system()
    if sys_name == "Windows":
        candidates = [
            Path(r"C:\Program Files\qemu\share\edk2-x86_64-code.fd"),
            Path(r"C:\Program Files\qemu\share\OVMF.fd"),
        ]
    elif sys_name == "Darwin":
        candidates = [
            Path("/opt/homebrew/share/qemu/edk2-x86_64-code.fd"),
            Path("/usr/local/share/qemu/edk2-x86_64-code.fd"),
        ]
    else:
        candidates = [
            Path("/usr/share/OVMF/OVMF_CODE_4M.fd"),
            Path("/usr/share/OVMF/OVMF_CODE.fd"),
            Path("/usr/share/edk2/x64/OVMF_CODE.4m.fd"),
            Path("/usr/share/edk2/x64/OVMF_CODE.fd"),
            Path("/usr/share/edk2-ovmf/x64/OVMF_CODE.fd"),
            Path("/usr/share/qemu/OVMF.fd"),
            Path("/usr/share/qemu/edk2-x86_64-code.fd"),
        ]

    for c in candidates:
        if c.is_file():
            return c
    raise RuntimeError(
        "UEFI firmware (OVMF / edk2-x86_64-code.fd) not found. "
        "Install ovmf/edk2 or pass --ovmf <path>."
    )


def _select_accel(software_tcg: bool) -> List[str]:
    if software_tcg:
        return ["-accel", "tcg,thread=multi,tb-size=1024", "-cpu", "max"]
    sys_name = platform.system()
    if sys_name == "Windows":
        return ["-accel", "whpx,kernel-irqchip=off", "-cpu", "qemu64"]
    if sys_name == "Linux" and os.path.exists("/dev/kvm") and os.access("/dev/kvm", os.R_OK | os.W_OK):
        return ["-accel", "kvm", "-cpu", "host"]
    if sys_name == "Darwin" and platform.machine() in ("x86_64", "AMD64"):
        return ["-accel", "hvf", "-cpu", "host"]
    return ["-accel", "tcg,thread=multi,tb-size=1024", "-cpu", "max"]


def _select_display(qemu_exe: str, explicit_display: str) -> str:
    if explicit_display:
        return explicit_display
    if platform.system() == "Windows":
        try:
            probe = subprocess.run(
                [qemu_exe, "-display", "help"],
                capture_output=True,
                text=True,
                timeout=5,
            )
            if probe.returncode == 0 and any(
                line.strip() == "sdl" for line in probe.stdout.splitlines()
            ):
                return "sdl"
        except Exception:
            pass
    return ""


def _launch_qemu(args: argparse.Namespace, disk_img: Path, iso_img: Path) -> None:
    boot_target = iso_img if args.iso else disk_img
    if not boot_target.is_file():
        raise RuntimeError(
            f"Boot image not found at {boot_target}. Build Artan OS first."
        )

    qemu_exe = shutil.which("qemu-system-x86_64")
    if not qemu_exe:
        raise RuntimeError("qemu-system-x86_64 not found in PATH.")

    ovmf_path = _find_ovmf(args.ovmf)
    accel_args = _select_accel(args.software_tcg)
    media_args = ["-cdrom", str(iso_img)] if args.iso else ["-drive", f"format=raw,file={disk_img}"]
    effective_display = _select_display(qemu_exe, args.display)
    display_args = ["-display", effective_display] if effective_display else []
    usb_pointer_dev = (
        "usb-mouse" if effective_display.lower().startswith("sdl") else "usb-tablet"
    )

    _log(
        f"[Artan OS] Launching QEMU ({args.cpus} vCPUs, {args.memory} RAM, "
        f"Accel={accel_args[1]}, Display={effective_display or 'default'}, "
        f"Pointer={usb_pointer_dev}, Media={boot_target.name})...",
        "cyan",
    )
    cmd = [
        qemu_exe,
        *accel_args,
        *display_args,
        "-smp",
        str(args.cpus),
        "-m",
        args.memory,
        "-rtc",
        "base=utc",
        "-machine",
        "q35",
        "-netdev",
        "user,id=net0,ipv6=on",
        "-device",
        "e1000,netdev=net0",
        "-device",
        "ich9-intel-hda",
        "-device",
        "hda-duplex",
        "-device",
        "qemu-xhci",
        "-device",
        usb_pointer_dev,
        "-device",
        "usb-kbd",
        "-drive",
        f"if=pflash,format=raw,readonly=on,file={ovmf_path}",
        *media_args,
        "-serial",
        "stdio",
        "-no-reboot",
    ]
    res = subprocess.run(cmd, cwd=str(ROOT_DIR))
    if res.returncode != 0:
        sys.exit(res.returncode)


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="build.py",
        description="Build Artan OS (bootloader, kernel, .artapp apps, SATA disk & UEFI Live ISO) and optionally run QEMU.",
    )
    parser.add_argument("--release", action="store_true", help="Build with Release LTO optimizations.")
    parser.add_argument("--run", action="store_true", help="Launch QEMU after building.")
    parser.add_argument("--reset-disk", action="store_true", help="Rebuild disk without preserving user/log files.")
    parser.add_argument("--boot-only", action="store_true", help="Skip build and boot existing image in QEMU.")
    parser.add_argument("--iso", action="store_true", help="Also build (or boot with --run/--boot-only) build/artan-os.iso.")
    parser.add_argument("--uninstalled", action="store_true", help="Build SATA disk without installed markers to test the 2-card Live Welcome screen.")
    parser.add_argument("--software-tcg", action="store_true", help="Use multi-threaded QEMU software TCG instead of WHPX/KVM/HVF.")
    parser.add_argument("--memory", default="4G", help="QEMU guest RAM size (default: 4G).")
    parser.add_argument("--cpus", type=int, default=6, help="QEMU virtual CPU count (default: 6).")
    parser.add_argument("--display", default="", help="Optional QEMU display backend (e.g. sdl, gtk, none; Windows defaults to sdl when available).")
    parser.add_argument("--ovmf", default="", help="Optional explicit path to OVMF / edk2-x86_64-code.fd.")
    return parser.parse_args(_normalize_argv(sys.argv[1:] if argv is None else argv))


def main(argv: Optional[Sequence[str]] = None) -> int:
    _ensure_tool_paths()
    args = parse_args(argv)
    os.chdir(ROOT_DIR)

    disk_img = ROOT_DIR / "build" / "artan-disk.img"
    iso_img = ROOT_DIR / "build" / "artan-os.iso"

    try:
        if not args.boot_only:
            _stage_and_build_images(args, disk_img, iso_img)
        if args.run or args.boot_only:
            _launch_qemu(args, disk_img, iso_img)
    except Exception as exc:
        _log(f"[Artan OS] ERROR: {exc}", "red")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
