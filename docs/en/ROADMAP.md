# Artan OS — Development Roadmap (`1.0.0.2701+`)

This reset roadmap summarizes the completed baseline (`1.0.0.2701`) and lists only the active next-generation milestones for **Artan OS**.

## Completed Baseline (Phases 0–22)

| Area | Summary |
| :--- | :--- |
| **Core Kernel & SMP** | Custom UEFI bootloader (`artan-boot`), 64-bit `#![no_std]` Rust kernel, APIC/IOAPIC/HPET, multi-core SMP bring-up, Ring 3 ELF64 isolation, ASLR, `W^X`, 4 KiB hardware stack guard pages, **56 syscalls**. |
| **Storage & Multi-FS** | AHCI SATA (`192 MiB` Hybrid UEFI + Native Journaled **AFS**), PCIe NVMe, Legacy ATA/IDE, UEFI Live ISO (`ARTAN_LIVE`), chunked `SYS_FS_OP`, R/W **FAT12/16/32**, R/O **NTFS 3.x**, R/W **ext4**, and POSIX permissions. |
| **Networking & Crypto** | Stateful TCP, DNS, DHCP, VirtIO-Net/e1000/RTL81xx, pure-Rust SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS**, SNTP, and **Ed25519** signing. |
| **Modular `.artdrv` Drivers** | Ring 3 `.artdrv` driver container & `libartan-drv` SDK with **11 system drivers** (Net, USB xHCI/HID, HDA Audio + jack sense/mic DMA, **Camera `camera_uvc.artdrv`**, Display, GPU, Bluetooth, Battery, Telemetry), **1 3rd-party probe** (12 `.artdrv`), and `[SVC]` protection. |
| **Hybrid Desktop Shell & Artan UI** | Single-source **34-module `artan-ui`** framework (`Sidebar` Card/Dock outline SVG icons, `SubPage`, `OptionList`, `Breadcrumb`, `Tooltip`, `Spinner`, `StackedBar`, Layer 5 `Fn+` OSD, `40px` blurred frosted-glass menus & dropdowns with disabled states, 98 `IconId`s), isolated **`desktop.artapp`** (`F2` rename, DnD) + **`shell.artapp`** (Layer 4 blurred Launcher Power menu, app context menu) + Watchdog recovery, Layer 5 **Properties & POSIX Permissions** dialog (`General | Permissions`, Copy Path, `Apply -> OK`), per-app notification blocking, `AdminAuthMode` (`Password` / `Confirm Only`), single-instance `Settings` & `Monitor` (`OPEN_ARGS`, per-process CPU%/Memory%), 5-weight **Artan Sans** font, `.artloc`, playable MP3/Ogg Vorbis + 8-channel mixer, and **21 `.artapp` apps** (clean names without `"Artan "` prefix, retaining `Artan UI Showcase`). |

---

## Active Roadmap

### Milestone A — Artan UI Kit Refactor, Settings, 44px Context Menus, Quick Settings & Performance ✅
- [x] **UI Kit Refactor & New Controls (`artan-ui/src/kit/`):** Rename `category_card` -> `tile` and `settingrow` -> `option_row`; add reusable **`GridView`**, **`Slider`**, **`ColorPicker`**, and explicit pixel-height `draw_text_px`.
- [x] **44px Context Menus Everywhere:** Standardize `44px` row height with icons across Desktop, Panel, Dockbar, Window Titlebar, and in-app custom menus (`File Manager`, `Terminal`, `Notepad`).
- [x] **Quick Settings Capsule & Submenus:** Larger `18px` live reactive icons (Wi-Fi signal, volume levels, dynamic battery % & charging) + compact `13px` text; short-click opens inline submenus (Wi-Fi, Bluetooth, Power), long-press (`420ms`) directly toggles ON/OFF.
- [x] **Settings (True Frosted-Glass):** Fix window transparency/blur pass-through (`Color::TRANSPARENT`), modernize Home & Wallpaper tabs with `GridView` (real wallpaper thumbnails), `Slider`, `SegmentedControl`, and live `ColorPicker` Accent Colors.
- [x] **High-Quality Image/Icon Scaling & Zero-Freeze Screenshots:** Premultiplied-alpha bilinear/bicubic scaling for crisp icons & zoomed photos; fast Fixed-Huffman LZ77 DEFLATE PNG encoder + async background kernel worker thread eliminating the 2–3s capture freeze.

### Milestone B — System Completeness (Tray API, Native Dialogs, F11 Fullscreen & Game Support) ✅
- [x] **Panel System Tray API (`SYS_SHELL_OP`):** Allow Ring 3 apps to register/unregister tray icons beside the Quick Settings capsule and handle click activation.
- [x] **Unified Native System Dialogs (`SYS_DIALOG = 53`):** Asynchronous event-driven (`WIN_EVENT_DIALOG_RESULT`) File Open/Save As, Delete Confirm, Error/Message, **Run as Administrator (UAC)** password verification, and **System Color Picker** dialogs wired into `Notepad`, `Photos`, and `File Manager`.
- [x] **F11 Fullscreen Application Mode:** Edge-to-edge fullscreen window toggle hiding panels, dockbar, and CSD headers (`Photos`, `Video`, games) with clean restore.
- [x] **Game Input Foundation (`SYS_INPUT_POLL = 54`):** Low-latency 128-bit raw scancode key-state bitmask, relative mouse deltas, and focus-scoped Pointer Lock (`Esc`/`Alt+Tab` release).

### Phase 23 — Desktop Productivity, Multi-Stream Media & Personalization
- [x] **23A — Trash, Enhanced File Manager & Smart Terminal:** Per-user `/Artan/Users/<user>/.Trash` (Desktop icon, move-to-Trash, restore, empty); File Manager live in-folder search and `GridView` image thumbnails; Terminal POSIX pipes & redirection (`|`, `>`, `>>`), `Tab` auto-completion, and persistent command history (`/Data/Apps/artan.terminal/history.txt`).
- [x] **23B — Real MP3 / Ogg Vorbis Decoders, Multi-Stream Audio Mixer, Microphone & Camera:** Pure-integer fixed-point playable `.mp3` and `.ogg` Vorbis decoders; per-application software PCM mixer; Intel HDA headphone/microphone jack sense surfaced in Panel, Quick Settings & Sound Settings; Intel HDA microphone/voice recording in `capture.artapp`; modular **`camera_uvc.artdrv`** driver & **`camera.artapp`** Camera app.
- **23C — Theme Studio (`.arttheme`), Custom Accent Colors & VirtIO-GPU 2D `.artdrv`:** Shareable `.arttheme` packages, timed wallpaper slideshow, and hardware-cursor VirtIO-GPU 2D (`1AF4:1050`) `.artdrv` driver.

### Phase 24A — TLS 1.3 Full X.509 Root CA Chain Verification, IPv6 & Network Manager UI ✅
- [x] Embedded Root CA trust store (`/System/Security/roots.ca` — 24 public WebPKI Root CAs) with pure-Rust **`SHA-384`**, **`RSA-PSS` / `PKCS#1 v1.5`**, and **`ECDSA P-256`** X.509v3 chain verification, RFC 6125 SAN hostname/wildcard matching, UTC validity enforcement, and RFC 8446 §4.4.3 `CertificateVerify` checks.
- [x] Pure-Rust **IPv6 (`NDP/SLAAC` + `ICMPv6` + `ping6` + dual-stack DNS `AAAA`)** stack and enhanced System Settings Network Manager UI (`IPv6`, `NDP` neighbor table, and `TLS Certificates & Root CAs` subpage).

### Phase 25 — True Multi-Core SMP Scheduler, USB Mass Storage & Security ✅
- [x] **25A — True Multi-Core AP Scheduler & Hardware Security Hardening:** Per-CPU runqueues, Chase-Lev work stealing, and race-free `TASK_STACK_BUSY` handoff for parallel Ring 3/0 execution across all online AP cores; `CR4.SMEP`/`SMAP` (`UserAccessGuard`) + `FSGSBASE` + `IA32_KERNEL_GS_BASE`; persistent `/Data/System/permissions.cfg` interactive Layer 5 **Runtime Permission Prompts** (`perm` command); optional `PBKDF2-HMAC-SHA256` + `ChaCha20-Poly1305` **Encrypted AFS Home Vault** (`/Artan/Users/<user>/Vault/*`, `vault` command, auto-zeroize on lock/sign-out).
- [x] **25B — Hot-Plug USB Mass Storage (BOT/SCSI) & Real ACPI AML Telemetry:** Full xHCI Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`) in `usb_xhci.artdrv`, automatic hot-plug mounting under `/Volumes/<label>` (`/Volumes/USB*`), Safe Eject (`eject` command & File Manager sidebar context action), USB Audio (UAC) / USB Video (UVC) class discovery, and real **ACPI AML** (`DSDT`/`SSDT`/`ECDT`) parser & `_BIF`/`_BST`/`_PSR`/`_TMP`/`_CRT` evaluator (`acpi`, `thermal`, `power`).

### Phase 26A — Artan Scripting Engine (`.artsc`) & Scheduled Task Daemon (`artand`)
- Lightweight shell scripting language using the **`.artsc`** extension (variables, conditionals, loops, exit codes) and a background cron/startup task daemon integrated with System Monitor's Services tab.

### Final Delivery (`15E`) — Graphical Artan OS Installer, OOBE & Hybrid USB Image
- Scheduled last: Live ISO GPT + AFS/FAT32 ESP installer, first-boot OOBE setup wizard, and hybrid GPT+ISO (`isohybrid`) bootable USB flash image.

---

## Documentation Index

See [`docs/README.md`](../README.md) for categorized links covering `build/`, `artan-ui/`, `kernel/`, `development/`, and `sdk/`.
