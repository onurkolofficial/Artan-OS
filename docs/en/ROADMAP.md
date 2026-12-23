# Artan OS — Development Roadmap (`1.0.0.2701+`)

This reset roadmap summarizes the completed v1.0 baseline (`1.0.0.2701`) and lists only the active next-generation milestones for **Artan OS**.

## Completed v1.0 Baseline (Phases 0–22)

| Area | Summary |
| :--- | :--- |
| **Core Kernel & SMP** | Custom UEFI bootloader (`artan-boot`), 64-bit `#![no_std]` Rust kernel, APIC/IOAPIC/HPET, multi-core SMP bring-up, Ring 3 ELF64 isolation, ASLR, `W^X`, 4 KiB hardware stack guard pages. |
| **Storage & Multi-FS** | AHCI SATA, PCIe NVMe, Legacy ATA/IDE, UEFI Live ISO (`ARTAN_LIVE`), journaled **AFS v1**, R/W **FAT12/16/32**, R/O **NTFS 3.x**, R/W **ext4**, and POSIX permissions. |
| **Networking & Crypto** | Stateful TCP, DNS, DHCP, VirtIO-Net/e1000/RTL81xx, pure-Rust SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS**, SNTP, and **Ed25519** signing. |
| **Modular `.artdrv` Drivers** | Ring 3 `.artdrv` v1 driver container & `libartan-drv` SDK with 10 system drivers (Net, USB xHCI/HID, HDA Audio, Display, GPU, Bluetooth, Battery, Telemetry), 3rd-party probe, and `[SVC]` protection. |
| **Hybrid Desktop Shell & Artan UI** | Single-source **`artan-ui`** framework shared across Ring 0 & Ring 3, isolated **`desktop.artapp`** + **`shell.artapp`** with Watchdog recovery, 5-weight **Artan Sans** TrueType default font, `.artloc` localization, 8-format image codec, video/audio codecs, and 18 native `.artapp` apps. |

---

## Active Roadmap

### Milestone A — Artan UI Kit Refactor, Settings 2.0, 44px Context Menus, Quick Settings & Performance ✅
- [x] **UI Kit Refactor & New Controls (`artan-ui/src/kit/`):** Rename `category_card` -> `tile` and `settingrow` -> `option_row`; add reusable **`GridView`**, **`Slider`**, **`ColorPicker`**, and explicit pixel-height `draw_text_px`.
- [x] **44px Context Menus Everywhere:** Standardize `44px` row height with icons across Desktop, Panel, Dockbar, Window Titlebar, and in-app custom menus (`File Manager`, `Terminal`, `Notepad`).
- [x] **Quick Settings Capsule & Submenus:** Larger `18px` live reactive icons (Wi-Fi signal, volume levels, dynamic battery % & charging) + compact `13px` text; short-click opens inline submenus (Wi-Fi, Bluetooth, Power), long-press (`420ms`) directly toggles ON/OFF.
- [x] **Settings 2.0 (True Frosted-Glass):** Fix window transparency/blur pass-through (`Color::TRANSPARENT`), modernize Home & Wallpaper tabs with `GridView` (real wallpaper thumbnails), `Slider`, `SegmentedControl`, and live `ColorPicker` Accent Colors.
- [x] **High-Quality Image/Icon Scaling & Zero-Freeze Screenshots:** Premultiplied-alpha bilinear/bicubic scaling for crisp icons & zoomed photos; fast Fixed-Huffman LZ77 DEFLATE PNG encoder + async background kernel worker thread eliminating the 2–3s capture freeze.

### Milestone B — System Completeness (Tray API, Native Dialogs, F11 Fullscreen & Game Support) ✅
- [x] **Panel System Tray API (`SYS_SHELL_OP`):** Allow Ring 3 apps to register/unregister tray icons beside the Quick Settings capsule and handle click activation.
- [x] **Unified Native System Dialogs (`SYS_DIALOG = 53`):** Asynchronous event-driven (`WIN_EVENT_DIALOG_RESULT`) File Open/Save As, Delete Confirm, Error/Message, **Run as Administrator (UAC)** password verification, and **System Color Picker** dialogs wired into `Notepad`, `Photos`, and `File Manager`.
- [x] **F11 Fullscreen Application Mode:** Edge-to-edge fullscreen window toggle hiding panels, dockbar, and CSD headers (`Photos`, `Video`, games) with clean restore.
- [x] **Game Input Foundation (`SYS_INPUT_POLL = 54`):** Low-latency 128-bit raw scancode key-state bitmask, relative mouse deltas, and focus-scoped Pointer Lock (`Esc`/`Alt+Tab` release).

### Phase 23 — Desktop Productivity 2.0, Multi-Stream Media & Personalization
- [x] **23A — Trash, Enhanced File Manager & Smart Terminal:** Per-user `/Artan/Users/<user>/.Trash` (Desktop icon, move-to-Trash, restore, empty); File Manager live in-folder search and `GridView` image thumbnails; Terminal POSIX pipes & redirection (`|`, `>`, `>>`), `Tab` auto-completion, and persistent command history (`/Data/Apps/artan.terminal/history.txt`).
- **23B — Real MP3 / Ogg Vorbis Decoders, Multi-Stream Audio Mixer & Microphone:** Fixed-point playable `.mp3` and `.ogg` Vorbis decoders, kernel software PCM mixer with per-app volume, and Intel HDA microphone recording (`capture.artapp`).
- **23C — Theme Studio (`.arttheme`), Custom Accent Colors & VirtIO-GPU 2D `.artdrv`:** Shareable `.arttheme` packages, timed wallpaper slideshow, and hardware-cursor VirtIO-GPU 2D (`1AF4:1050`) `.artdrv` driver.

### Phase 24A — TLS 1.3 Full X.509 Root CA Chain Verification, IPv6 & Network Manager UI
- Embedded Root CA trust store (`/System/Security/roots.ca`) with pure-Rust `RSA-PSS` / `ECDSA P-256` X.509 chain, SAN hostname, and expiry validation.
- IPv6 stack (NDP/SLAAC + ICMPv6) and dedicated Network Manager settings diagnostics.

### Phase 25 — True Multi-Core SMP Scheduler, USB Mass Storage & Security 2.0
- **25A — True Multi-Core AP Scheduler & Hardware Security Hardening:** Per-CPU runqueues with work stealing for true parallel Ring 3 execution across AP cores; `CR4.SMEP`/`SMAP` + `FSGSBASE`; interactive **Runtime Permission Prompts**; optional `ChaCha20-Poly1305` **Encrypted AFS Home Vault**.
- **25B — Hot-Plug USB Mass Storage (BOT/UAS) & Real ACPI Telemetry:** Plug-and-play USB flash drives under `/Volumes/USB*` with safe eject, real ACPI AML `_BST`/`_BIF`/`_TMP` battery & thermal telemetry, and USB Audio/UVC groundwork.

### Phase 26A — Artan Scripting Engine (`.artsc`) & Scheduled Task Daemon (`artand`)
- Lightweight shell scripting language using the **`.artsc`** extension (variables, conditionals, loops, exit codes) and a background cron/startup task daemon integrated with System Monitor's Services tab.

### Final Delivery (`15E`) — Graphical Artan OS Installer, OOBE & Hybrid USB Image
- Scheduled last: Live ISO GPT + AFS/FAT32 ESP installer, first-boot OOBE setup wizard, and hybrid GPT+ISO (`isohybrid`) bootable USB flash image.

---

## Documentation Index

See [`docs/README.md`](../README.md) for categorized links covering `build/`, `artan-ui/`, `kernel/`, `development/`, and `sdk/`.
