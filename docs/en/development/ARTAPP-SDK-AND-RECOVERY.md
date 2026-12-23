# Phases 14–15D: `.artapp` App Architecture, SDK, Kernel Recovery & UEFI Live ISO

This document summarizes **Phase 14** (single-file `.artapp` binary containers, Ring 3 crash isolation, `libartan` / `libartan-ui` SDK, and `.artloc` localization) and **Phases 15A–15D** (Ring 0 Kernel Recovery Environment, Boot/Lock screens, 8-format Image Codecs, and Bootable UEFI Live ISO).

## 1. Phase 14 — `.artapp` Containers, Crash Isolation & Ring 3 SDK
- **`.artapp` Binary Container Format (`shared/src/artapp.rs`, `tools/artapp-pack`):** Single-file binary container (`"ARTAPP\0\0"` magic header + IEEE 802.3 CRC32 verification) bundling `app.manifest`, ELF64 executable, PNG app icon, and optional `.artloc` locale packs (or installer payload).
- **Ring 3 Crash Isolation (`kernel/src/crash.rs`, `kernel/src/arch/idt.rs`):** Hardware faults (`#PF`, `#GP`, `#UD`, `#DE`) in user space terminate only the offending process while keeping the kernel and desktop intact, persisting crash dumps to `/Data/Logs/System/crash_*.log` and offering a live Restart/Dismiss recovery dialog.
- **Developer SDK (`sdk/libartan`, `sdk/libartan-ui`):** Standalone `#![no_std]` Ring 3 application lifecycle (`onCreate`, `onStart`, `onMouseMove`, `onMouseDown`, `onKeyDown`, `onThemeChanged`, `onLanguageChanged`, `onClose`), `libartan::locale` (`.artloc`), `libartan::logger` (`/Data/Logs/{app.id}/log.txt`), `libartan::clipboard`, `libartan::dnd`, and `libartan::notify`.
- **Standard Data & Log Hierarchy:**
  - System apps: `/System/Apps/*.artapp`
  - User apps: `/Artan/Apps/*.artapp`
  - Persistent app data: `/Data/Apps/{app.id}/*`
  - App & system logs: `/Data/Logs/{app.id}/log.txt` and `/Data/Logs/System/crash*`
  - User home directories: `/Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures,Videos}`

## 2. Phase 15A — Ring 0 Kernel Recovery Environment & `fsck`
- **`kernel/src/recovery.rs`:** Self-contained kernel-resident graphical recovery menu and interactive Ring 0 `recovery>` shell operating independently of Ring 3 apps, configs, or TrueType fonts.
- **FAT16/FAT32 Integrity Auditor & Repair (`fs::fat::audit_and_repair`):** FAT1/FAT2 mirror resync, cluster chain cycle/cross-link detection, orphaned cluster reclamation, and core VFS skeleton directory repair (`fsck`, `fsck repair`).
- **Verification & Safe Boot:** IEEE 802.3 CRC32 verification of `.artapp` packages and `.artloc` catalogs, UI/autostart reset, default admin account recovery, `/Data/System/boot_mode.cfg` (`normal|safe|recovery`, `once=true`), and early `F8` (Safe Mode) / `F9` (Recovery) boot hotkeys.

## 3. Phases 15B & 15C — Boot Screens, Full-Screen Lock, Sessions & Image Codecs
- **Boot & Power Transition Screens (`kernel/src/ui/boot_splash.rs`):** Pure-black (`#000000`) boot splash with Artan logo + pure-integer Q4 SDF anti-aliased spinner, `/Data/System/pending_update.cfg` offline update screen, minimal theme-adaptive Welcome screen, and full-screen `Shutting down...` / `Restarting...` transitions.
- **Full-Screen Lock & Multi-User Sessions (`lock_screen.rs`, `security.rs`):** Privacy-first wallpaper-only Lock & Sign-In screen with corner widgets plus full Sign Out (`logout`) and Switch User (`switchuser`) session transitions.
- **2-Mode Artan Launcher & Dockbar:** Panel / Full-Screen, Grid / List, A–Z / Flat, S/M/L icon sizes; drag-to-reorder Dockbar; per-surface (Panel / Window / Launcher) blur & opacity controls with Power Saver FX override.
- **8-Format Kernel Image Codec Suite (`kernel/src/image/`):** Zero-dependency `PNG`, `JPEG`, `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, and `PNM` decoders.

## 4. Phase 15D — Bootable UEFI Live ISO & `ARTAN_LIVE` RAM-Disk
- **`scripts/IsoImageBuilder.cs` & `scripts/build.ps1 -Iso`:** Zero-dependency pure-C# ECMA-119 ISO9660 + El Torito UEFI (`0xEF`) image builder (`build\artan-os.iso`).
- **`BootInfo` v3 Live RAM-Disk (`boot/src/main.rs`, `ahci.rs`, `fs/mod.rs`):** Preloads the `ARTAN_LIVE` FAT image into memory during UEFI Live ISO boot and seamlessly mounts it as a writable root filesystem whenever no formatted persistent physical disk is attached.
- **VirtualBox 7.x Hardening:** Bounded COM1 UART TX loops and `vmm.rs` `IA32_EFER.NXE` detection preventing bit-63 `#PF (RSVD)` faults on hypervisors masking NX.
