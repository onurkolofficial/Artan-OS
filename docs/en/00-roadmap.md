# Artan OS — Development Roadmap

This document outlines the phased, sequential plan for building **Artan OS** completely from scratch. Each phase ends with a verifiable, working milestone.

## Core Principles

- **From-Scratch Bootloader & Kernel:** Not a Linux distribution; built around our own custom UEFI bootloader (`artan-boot`) and 64-bit kernel (`artan-kernel`).
- **Zero External OS/UEFI Crates:** UEFI protocol bindings, ELF loading, memory managers, and hardware drivers are implemented directly inside the repository.
- **Language & Architecture:** `#![no_std]` Rust + inline `x86_64` Assembly.
- **Host Environment:** Native Windows development using `rustup` + `QEMU` (OVMF UEFI).

---

## Phases

### Phase 0 — Skeleton & Toolchain Setup (Completed)
- Install Rust (`x86_64-unknown-uefi`, `x86_64-unknown-none`) and QEMU on Windows.
- Establish a simple, clearly separated directory layout (`boot/`, `kernel/`, `shared/`, `scripts/`, `docs/`).
- Draft the shared `BootInfo` ABI contract.
- Verify that both `artan-boot` and `artan-kernel` compile cleanly.

### Phase 1 — Bootloader to Kernel Handoff (Completed)
- Implement raw UEFI `SystemTable`, `BootServices`, `GOP`, and `SimpleFileSystem` bindings in `artan-boot`.
- Read `kernel.elf` from the EFI System Partition (ESP) and load its segments via an ELF64 loader.
- Set up higher-half page tables (`PML4`), call `ExitBootServices`, and jump to `kernel_main(&BootInfo)`.
- Initialize COM1 serial logging and render early text/status screen on the framebuffer inside `artan-kernel`.

### Phase 2 — CPU Tables, Interrupts, and Input (Completed)
- Configure the GDT (Global Descriptor Table) and 64-bit TSS (with `IST1` Double Fault stack).
- Set up the 256-entry IDT, assembly ISR stubs, and CPU exception handlers (including `#BP` self-test).
- Initialize dual 8259A PIC (`32..47`), `100 Hz` 8254 PIT timer, and 8042 PS/2 keyboard driver with interactive console.

### Phase 3 — Memory Management (Completed)
- Build the Physical Memory Manager (PMM) backed by the normalized UEFI memory map.
- Build the Virtual Memory Manager (VMM) managing 4-level `x86_64` paging and unmapping boot identity entries.
- Implement a coalescing kernel heap allocator enabling Rust's `alloc` crate, plus live `mem` / `heaptest` shell commands.

### Phase 4 — Multitasking & User Space (Completed)
- Implement kernel threads, preemptive context switching, and a Round-Robin scheduler.
- Transition into `Ring 3` user mode with a hardware `syscall`/`sysretq` interface and Ring 3 fault isolation.

### Phase 5A — Storage, AHCI SATA, FAT & VFS (Completed)
- PCI bus scanner and AHCI 1.3 SATA DMA block device driver (`IDENTIFY` + `READ DMA`).
- Unified VFS mounting FAT12/16/32 (`/disk`) and writable in-memory RamFS (`/ram`).
- Interactive `ls`, `cat`, `write`, `mkdir`, `rm`, `disk` shell commands and `SYS_READ_FILE` / `SYS_WRITE_FILE` syscalls.

### Phase 5B — Native Directory Hierarchy, `user/` SDK & ELF64 Loader (Completed)
- Unified Overlay VFS rooted at Artan OS's native hierarchy (`/Boot`, `/Artan/*`, `/Data/*`, `/System/*`).
- Per-process isolated `CR3` virtual address spaces and Ring 3 ELF64 loader (`elf_loader.rs`).
- Standalone `user/` crate (`libartan` + compiled Ring 3 apps `hello.elf`, `sysinfo.elf`, `listdir.elf`).

### Phase 5C — Artan UI Graphical Desktop & PS/2 Mouse (Completed)
- 8042 PS/2 auxiliary mouse driver (`IRQ12`) and double-buffered Artan UI compositor (`Compositor`).
- `/System/ui/Themes/artan-ui.cfg`-themed Artan UI Window Manager featuring draggable **Artan Terminal**, interactive **File Manager (`filemanager`)**, and live **System Monitor** windows.

### Phase 6 — Persistent Disk Writing & System Visual Assets (Completed)
- AHCI SATA `WRITE DMA EXT` (`0x35`) / `WRITE DMA` (`0xCA`) and `FLUSH CACHE` (`0xEA` / `0xE7`) hardware block writes.
- Writable `FAT16`/`FAT32` driver with mirrored FAT updates, VFAT `LFN` creation, copy-on-write `write_file`, `create_dir`, and `remove`.
- Persistent `64 MiB` MBR + FAT16 raw disk image (`build/artan-disk.img`), `SYS_MKDIR` / `SYS_REMOVE` / `SYS_SYNC` syscalls, Ring 3 `/Artan/Apps/note.elf`, and `assets/` -> `/System/ui/{Images,Wallpapers}` staging.

### Phase 7A — Unified Image Codec Suite & Artan UI Effects Engine (Completed)
- Zero-dependency, pure-integer `#![no_std]` **8-format image codec suite (`kernel/src/image/`)**: **PNG** (Zlib/DEFLATE), **JPEG** (Baseline `SOF0` + Progressive `SOF2`), **GIF** (`GIF87a/89a` LZW + multi-frame `AnimatedImage`), **WebP** (Lossless `VP8L` RFC 9649 + Lossy `VP8 ` RFC 6386 + `VP8X`/`ALPH`/`ANMF`), **BMP** (`CORE`–`V5`, `RLE8`/`RLE4`/`BITFIELDS`), **ICO/CUR**, **TGA** (raw/RLE), and **PNM (`P1`–`P6`)** with alpha-weighted smooth (`scale_smooth`) and Catmull-Rom bicubic (`scale_cover`) resampling.
- **Per-Surface Artan UI Effects Engine (`effects.rs`):** Independent blur (`0..16 px`) and opacity (`96..255`) for Panels, Application Windows, and Launcher; O(1) sliding-window frosted-glass backdrop blur, multi-layer soft shadows, **non-destructive Power Saver visual override**, and `imginfo` / `fx` shell commands.

### Phase 7B — Real-Time Clock (CMOS / RTC) & Desktop Architecture (Completed)
- `x86_64` CMOS/RTC hardware clock driver (BCD/Binary decoding, century & timezone offset support).
- Live date/time display on active panels and real FAT creation/modification timestamps on persistent disk writes.
- **Modular Artan UI Desktop Architecture:** 3-mode persistent `PanelManager` (`TopOnly`, `BottomOnly`, `TopAndBottom`), dynamic `WindowManager` with 3 controls (`—`, `□`, `×`) + 8-way edge/corner resizing, and formal `onCreate -> onStart -> onResume <-> onPause -> onSaveState -> onClose` `DesktopApp` lifecycle.

### Phase 7C — Artan Start Menu, Wallpaper Manager & Light/Dark Themes (Completed)
- Panel-aware frosted-glass **Artan Start Menu** (`logo.png` header, app launchers, quick theme toggle, and hardware **Reboot / ACPI Shutdown** power controls).
- Live system-wide **Light Theme (`Artan UI Light`)** and **Dark Theme (`Artan UI Dark`)** switching.
- Interactive **Wallpaper & Appearance** app previewing and applying `/System/ui/Wallpapers/wallpaper_01..09.jpg` and persisting theme, panel, and wallpaper choices across cold reboots in `/Data/System/desktop.cfg` & `/System/ui/Themes/artan-ui.cfg`.

### Phase 7D — System Animation Engine & Bicubic Wallpaper Pipeline (Completed)
- `100 Hz` timer-synchronized `Q16` fixed-point tweening engine with 6 easing curves (`Linear`, `SmoothStep`, `CubicOut`, `CubicIn`, `QuartOut`, `SpringOut`) and live `anim` shell control.
- Smooth window open spring bloom, close dissolve, fly-to-pill minimize/unminimize, maximize/panel reflow glides, focus gradient cross-fades, and Start Menu slide/fade animations.
- Ortho-normalized JPEG `IDCT`, JFIF `4:2:0` bilinear chroma interpolation, and single-pass 2-stage separable **Catmull-Rom Bicubic** (`load_from_vfs_cover`) wallpaper resampling.

### Phase 7E — Artan UI Component Toolkit, Live Previews & Floating Panels (Completed)
- Reusable native **Artan UI** widget library (`kernel/src/ui/kit/`), client pointer capture/hover, and extended PS/2 keyboard navigation: `Layout` (`Vertical` / `Horizontal`), `Card`, `Label`, `Divider`, `Button`, `TextBox`, `CheckBox`, `ToggleSwitch`, `SelectBox`, `Slider`, `ProgressBar`, `TabBar`, and `ListView`.
- Refactored 3-tab **Wallpaper & Appearance** (`SettingsApp`) with live effects/animation sliders plus the interactive **Artan UI Component Studio** (`open uikit`) app.
- Unobstructed live window thumbnail caching (`Compositor::capture_thumbnail`), `250 ms`-dwell frosted-glass **Dockbar Hover Preview (`dock_preview.rs`)**, MRU live-preview **`Alt+Tab` Task Switcher (`task_switcher.rs`)**, and persistent toggleable **Floating Panels (`panel_floating`)**.

---

### Phase 7F — Artan UI Theme-Aware Icon Pack (Completed)
- Native **Artan UI Icon Pack** (`kernel/src/ui/icons.rs`, `/System/ui/Icons/artan-pack.cfg`) with 31 crisp icons that adapt automatically to Light and Dark `ArtanTheme` palettes.
- Unified `AppIcon` rendering supporting both pack icons (`AppIcon::Pack`) and cached smooth-scaled VFS PNG/JPEG assets (`AppIcon::Image`).

### Phase 8 — Artan Application Icon System (Completed)
- `DesktopApp::app_icon() -> AppIcon` contract implemented across all built-in apps.
- Renders each app's `18x18` icon on the **far left of every window title bar**, Start Menu, `Alt+Tab` switcher cards, Dockbar pills, and Dockbar hover previews.

### Phase 8A — Selectable Dockbar Display Modes (Completed)
- Persistent selectable dockbar display modes (`DockDisplayMode`): **Icon-Only** (`IconOnly`) and **Icon + Title** (`IconAndTitle`).
- Live toggling via `SettingsApp` and `panel dock <icon|title>` persisted in `/Data/System/desktop.cfg`.

### Phase 8B — Desktop Shortcuts, Marquee Selection & Context Menus (Completed)
- Drag-and-drop `86x90`-grid **desktop shortcuts** on `DesktopSurface`, persisted in `/Data/Artan/desktop_icons.cfg`.
- Multi-item rubber-band **Marquee selection rectangle**, double-click/`Enter` launch, `Delete` removal, and frosted-glass **right-click `ContextMenu`** (`context_menu.rs`).

### Phase 9 — Artan UI Dialog Windows (Completed)
- Reusable modal, theme-aware dialog suite (`kernel/src/ui/dialog.rs`): `MessageBox` (`Info`/`Warn`/`Error`/`Success`), `ConfirmDialog`, `InputDialog`, and VFS-browsing `FileDialog` (Open / Save As) plus the `dialog` CLI command.

### Phase 10 — Artan User Accounts & Administrator Privileges (Completed)
- Multi-user accounts (`/Artan/Users/<user>`), salted iterative password hashing (`/Data/System/users.cfg`), default `artan` (Admin) and `misafir` (Standard) accounts (`kernel/src/security.rs`).
- Graphical frosted-glass **Lock / Switch-User Screen (`lock_screen.rs`)**, elevation & user commands (`lock`, `whoami`, `users`, `su`, `sudo`, `useradd`, `passwd`), and VFS system write protection on `/Data/System` & `/System/ui/Themes`.

### Phase 11 — Font Subsystem & Full Turkish UTF-8 Typography (Completed)
- Native `8x16` + integer-scaled (`2x`–`4x`) font engine (`kernel/src/font.rs`, `/System/Fonts/*.afnt`) with full **Turkish UTF-8 (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`)** and UI/currency symbols (`•, °, ₺, €, —, ×, ✓`).
- Selectable `Artan Sans`, `Artan Mono`, and `Artan Bold` font profiles, UTF-8 char-safe `TextBox` editing, and the `font` shell command.

### Phase 12 — Timezones, Date Formats, Keyboard Layouts & Localization (Completed)
- Regional timezone presets (`Istanbul UTC+03`, `UTC`, `Berlin`, `Baku`, `New York`, `Tokyo`), customizable **date (`DD.MM.YYYY`, `YYYY-MM-DD`, `MM/DD/YYYY`)** and **time (`24h`/`12h`)** formats (`/Data/System/clock.cfg`).
- Live-switchable **Turkish Q**, **Turkish F (TS 2117)**, and **US QWERTY** keyboard layouts (`Alt+Shift` or `kbd <trq|trf|us>`), `/System/Languages/{tr-TR,en-US}.txt` live `i18n` engine, and 4th **Region & Language** Settings tab.

### Phase 13 — Drivers & Hardware Enablement (Completed)
- **Phase 13A — Network Driver & TCP/IP Stack (`drivers/net/`):** PCI **Intel `e1000`** Bus-Master DMA NIC driver, Ethernet II, ARP, IPv4, ICMP Echo (`ping`), UDP, **DHCP client**, TCP SYN probe, and Wi-Fi profile management (`net`, `dhcp`, `ping`).
- **Phase 13B — Audio Driver (`drivers/audio.rs`):** PCI **Intel HD Audio (HDA)** MMIO / **AC'97** probing, hardware 8254 PIT Channel 2 PC Speaker tone/chime synthesizer, and persistent master volume/mute mixer (`audio`, `vol`).
- **Phase 13C — Bluetooth Driver (`drivers/bluetooth.rs`):** PCI/USB Bluetooth HCI controller probe, power/discoverable state machine, and persistent paired-device registry (`bt`).
- **Phase 13D — Battery & Power Management (`drivers/battery.rs`):** ACPI EC (`0x66`) power-source probe and persistent power profiles (`Performance`, `Balanced`, `PowerSaver` — `battery`, `power`).
- **Phase 13E — Monitor / Display Driver (`drivers/display.rs`):** UEFI GOP panel telemetry, live **screen brightness (`40..100%`)**, and **Night Light** warm color filter (`display`).
- **Phase 13F — Graphics Card (GPU) Driver (`drivers/gpu.rs`):** PCI Display Controller (`0x03`) enumeration (QEMU/Bochs VGA, VirtIO-GPU, Intel, AMD, NVIDIA) with BAR0 VRAM & IRQ reporting (`gpu`).
- **Phase 13G — Storage Drivers (`drivers/storage.rs`):** AHCI SATA, PCI **NVMe (`01:08:02`)** BAR0 MMIO version/queue probing, and live **MBR/GPT (`EFI PART`)** partition table inspection (`storage`).
- **Phase 13H — Processor (CPU) Drivers (`drivers/cpu.rs`):** Safe `x86_64` `CPUID` vendor/brand/feature detection (`SSE2/SSE4.2/AVX/APIC/x2APIC/RDRAND`), `IA32_APIC_BASE` MSR, and live **ACPI RSDP -> XSDT/RSDT -> MADT (`"APIC"`)** multi-core SMP topology (`cpuinfo`).
- **Phase 13I — Input Device Drivers (`drivers/usb_xhci.rs`, `drivers/mouse.rs`):** PCI **USB 3.x xHCI (`0C:03:30`)** MMIO + root port enumeration (`usb`, `lspci`), **PS/2 IntelliMouse 4-byte scroll wheel** (wired into `ListView`), and configurable mouse sensitivity (`50..200%`).
- **Hardware & Device Manager (`devices.rs`):** Unified 4-tab Artan UI desktop app controlling and inspecting all Phase 13A–13I hardware (`open devices`).

---

### Phase 14 — Crash Protection, Independent Ring 3 App Architecture & `.artapp` Format (Completed)
- **Phase 14A — Codebase & Default UI English Standardization:** Standardized all source strings, shell/kernel logs, and default UI text to clean English ahead of the modular `locales/` localization engine.
- **Phase 14B — Crash Protection, Watchdog & Feedback System:** Completed zero-alloc graphical Kernel Recovery Screen (`kernel/src/crash.rs`), `SYS_REPORT_CRASH` syscall, persistent `/Data/Logs/crashes/*.log` crash dumps, automatic window/SHM reclamation on Ring 3 process death, Artan 1.0 Crash Feedback Dialog (**Restart** / **Close**), `crashtest.artapp` verifier, and ANR watchdog.
- **Phase 14C — Ring 3 Window Server, Shared Memory (`SHM`) & Artan SDK (`sdk/`):** Completed `SYS_BRK`/`SHM_*`/`WIN_*`/`GET_THEME`/`GET_SYSINFO` syscalls, HHDM direct `ARGB32` frosted-glass compositing (`RemoteWindowApp`), `sdk/libartan` (`#[global_allocator]` + `AppSettings`) + `sdk/libartan-ui` (`ArtanApp`, `ArtanWindow`, `Canvas`, Artan 1.0 widgets), and the flagship standalone modular Ring 3 GUI application (**Artan Calculator** in `apps/artan_calculator/`).
- **Phase 14D — `.artapp` Single-File Application Container & Dynamic Launcher:** Completed CRC32-verified single-file binary container (`shared/src/artapp.rs`: `ArtAppHeader` + `Manifest` + `Elf64` + `IconPng`), `scripts/ArtAppPacker.cs` / `scripts/build-app.ps1` / `tools/artapp-pack` packagers, kernel `.artapp` loader (`kernel/src/task/artapp.rs`), and dynamic Start Menu / File Manager / Terminal `.artapp` discovery with embedded PNG icons.
- **Phase 14E — Built-In App Migration to Independent `.artapp` Processes:** Migrated all desktop apps (`calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `crashtest`) into isolated Ring 3 `.artapp` packages with bespoke 48×48 embedded PNG icons and published developer documentation under `docs/dev/`.
- **Phase 14F — `.artloc` Localization System & Ring 3 SDK Language API:** Completed zero-dependency `.artloc` v1 format (`shared/src/artloc.rs`), separate system language catalogs (`/System/Languages/en-US.artloc`, `/System/Languages/tr-TR.artloc`), dynamic locale pack discovery with `en-US` fallback (`kernel/src/i18n.rs`), `SYS_GET_LOCALE`/`SYS_TRANSLATE`/`SYS_LIST_LOCALES`/`SYS_GET_EXEC_PATH` syscalls, live `WIN_EVENT_LANG_CHANGED` broadcasting, `.artapp` `section_kind::LOCALES` bundling, Ring 3 `libartan::locale` SDK (`LocaleCatalog`, `tr_sys`, custom app keys, `onLanguageChanged`), and live localization across the desktop shell and all Ring 3 apps (including the dynamic Language selector in Settings).

### Phase 15 — Kernel Recovery Tools & Artan OS Installer
- **Phase 15A — Kernel Recovery Tools, `fsck` & Safe Boot Mode (Completed):** Built standalone kernel-resident (`Ring 0`) **Artan OS Kernel Recovery Environment** (`kernel/src/recovery.rs`: interactive graphical menu + Ring 0 `recovery>` Recovery Shell independent of Ring 3 apps), real **FAT16/FAT32 integrity auditor & repairer** (`fs::fat::audit_and_repair` + `fsck [repair]`: FAT1/FAT2 mirror resync, cluster chain/cycle/cross-link audit, orphaned cluster reclamation & VFS skeleton repair), `.artapp` (CRC32) / `.artloc` package verification, UI & autostart reset, crash log inspector, default Admin account recovery, `/Data/System/boot_mode.cfg` + early `F8`/`F9` boot triggers, and **Safe Boot Mode (`SAFE MODE`)**.
- **Phase 15B — Pure-Black Boot Animation, Minimal Welcome, Update & Power Transition Screens (Completed):** Pure-black (`#000000`) **Artan OS Boot Splash Animation** (`kernel/src/ui/boot_splash.rs`: Artan logo + pure-integer Q4 SDF anti-aliased spinning ring, ~2.4s smooth pacing, `F8` Safe Mode / `F9` Recovery footer), offline **System Update Screen** (`/Data/System/pending_update.cfg`), minimal Windows-style theme-adaptive **Welcome Screen**, and matching full-screen **`Shutting down...` / `Restarting...`** power transition screens.
- **Phase 15C — Full-Screen Corner-Widget Lock Screen, Multi-User Sessions & Kernel Modernization (Completed):** Privacy-first full-screen **Lock & Sign-In Screen** (`lock_screen.rs`) and full **Sign Out / Switch User** session lifecycle; 2-mode (**Panel / Full-Screen**, **Grid / List**, **A–Z / Flat**, **S/M/L**) **Artan Launcher** (`start_menu.rs`); drag-to-reorder **Dockbar** (`panel.rs`); per-surface blur/opacity + **Power Saver FX override**; **8-format kernel image codec suite (`GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`)**; and **Kernel-Wide Canonical Constants (`kernel/src/constants.rs`, `kernel/src/ui/constants.rs`)** unifying all drivers, core subsystems, and UI parsers in 100% English.
- **Phase 15D — Bootable UEFI Live ISO, `ARTAN_LIVE` RAM-Disk, Full UI Animations & Data Layout (Completed):** Built zero-dependency pure-C# ECMA-119 ISO9660 + El Torito UEFI (`0xEF`) image builder (`scripts/IsoImageBuilder.cs`, `build.ps1 -Iso`), `BootInfo` v3 writable in-memory `ARTAN_LIVE` RAM-Disk (`boot/src/main.rs`, `ahci.rs`, `fs/mod.rs`), VirtualBox 7.x compatibility fixes (bounded COM1 TX, `vmm.rs` `IA32_EFER.NXE` bit-63 guard), full UI hover/open/close/morph animation polish across menus, popups, dialogs, launcher, dock, and windows, standardized `/Data/Apps/{app.id}/*` and `/Data/Logs/{app.id}/log.txt` storage layout, `libartan::logger` SDK logger, and bilingual build/VM guides (`docs/*/00-build-guide.md`).
- **Phase 15E — Graphical Artan OS Installer, OOBE & Hybrid USB Image (Planned — Scheduled Last):** Implemented as the final stage once core hardware, SDK, and app milestones are complete; Live ISO installer supporting GPT + FAT32 ESP partitioning, formatting, and OS deployment onto target SATA/NVMe/VirtualBox VDI disks, first-boot setup wizard (OOBE: language, keyboard, timezone, admin account), and hybrid GPT+ISO (`isohybrid`) bootable USB flash image.

---

## Future Development Plan (Phase 16 – Phase 26)

### Phase 16 — Real Hardware, True Multi-Core (SMP) & Hypervisor Enablement (Completed)
- **Phase 16A — True SMP, Local APIC / I/O APIC & High-Precision Timers (Completed):** ACPI MADT (`Type 0/1/2/5`) & `"HPET"` parsing (`cpu.rs`), `100 MHz` 64-bit HPET monotonic clock (`apic.rs`), full masking of legacy dual 8259A PICs in favor of Local APIC + I/O APIC (`IRQ1` Keyboard, `IRQ12` Mouse) and an HPET-calibrated `100 Hz` LAPIC periodic timer (`Vector 32`), real `0x8000` 16->32->64-bit AP trampoline + `INIT-SIPI-SIPI` multi-core bring-up with per-CPU GDT/TSS/`#DF` IST1 (`gdt::init_ap`), per-AP periodic LAPIC timers (`Vector 253`), SMP IPI job dispatch (`Vector 254`), and `cpuinfo`/`smp [ping]` diagnostics.
- **Phase 16B — USB HID (xHCI) Keyboard, Mouse & Absolute Pointer (`USB Tablet`) (Completed):** Full bare-metal **USB 3.x xHCI Host Controller + USB HID** stack (`kernel/src/drivers/usb_xhci.rs`: BIOS `USBLEGSUP` handoff, `HCRST`, Scratchpad/DCBAA, 256-TRB Command/Event Rings, Root Hub port reset, `Enable Slot`/`Address Device`/`Configure Endpoint`, live **HID Report Descriptor parser**); seamless uncaptured pointer (`mouse::inject_absolute`, `0..32767`) for QEMU `usb-tablet` (`0627:0001`), VirtualBox USB Tablet (`80EE:0021`), and generic USB mice/keyboards routed through active TR-Q/TR-F/US layouts (`keyboard::inject_usb_hid_report`), exposed via `usb` CLI, Device Manager, and default QEMU `-device usb-tablet -device usb-kbd` in `build.ps1`.
- **Phase 16C — Storage Expansion (Real NVMe I/O, Legacy ATA/IDE PIO, Unified Block Backend & Full GPT / `> 2 GiB` FAT32) (Completed):** Full bare-metal **PCIe NVMe 1.x** Admin/I/O queue block driver (`kernel/src/drivers/nvme.rs`: `Identify Controller/Namespace`, 512 B / 4096 B native LBAs, hardware NVM Read/Write/Flush), VirtualBox-default `PIIX4` IDE-compatible **Legacy ATA/IDE PIO LBA28/LBA48** driver (`kernel/src/drivers/ata_ide.rs`), automatic priority **Unified Root Block Backend** (`AHCI SATA -> PCIe NVMe -> Legacy ATA/IDE -> Live ISO RAM-Disk`), live 128-entry GPT/MBR scanning across every physical disk (`storage.rs`), and hardened `kernel/src/fs/fat.rs` with full 128-entry GPT partition discovery, 64-bit LBA arithmetic, `O(1)` FAT32 `FSInfo` read/sync, and `32 MiB` single-file R/W limit.
- **Phase 16D — High-FPS Graphics (Dirty-Rect), Multi-Resolution Modesetting & Hardware DMA Audio (Completed):**
  - **Dirty-Rect Partial Blitting & 64-Bit Diff:** Added zero-alloc 16-rect `DirtyRegion` coalescing in `Compositor`, 64-bit (`u64`) two-pixel VRAM diff scanning, localized `O(1)` cursor & clock-bar repaints (`render_clock_bar_only`), and live `perf [dirty on|off]` telemetry.
  - **Runtime Multi-Resolution Display Modesetting:** Bochs VBE/BGA (`0x01CE`/`0x01CF`, QEMU VGA & VirtualBox VBoxVGA/VBoxSVGA) and VMware SVGA II (`15AD:0405`, VirtualBox VMSVGA) hardware modesetting (`display.rs`), live `Compositor::resize` + `ArtanDesktop::resize` (`1024×768`, `1280×720`, `1600×900`, `1920×1080`), `/Data/System/display.cfg` persistence, and `display mode <WxH>`.
  - **Intel HDA & AC'97 Hardware DMA Audio & Multi-Format Audio Engine:** Full Intel HD Audio (`04:03`: Immediate Command + CORB/RIRB AFG/DAC/Pin, 4-entry BDL `48 kHz 16-bit Stereo` Bus-Master DMA) and Intel AC'97 (`04:01`: `NAMBAR`/`NABMBAR` BDL DMA); zero-dependency **multi-format kernel audio engine** (`kernel/src/audio/`: playable `.wav` 6 subcodecs, full lossless `.flac`, `.aiff`/`.aif`, `.au`/`.snd`, `.artau`, Ogg-FLAC; full ID3v2/v1/Vorbis/Opus/MP4 tag & metadata probers for `.mp3`/`.mp2`, `.ogg`/`.oga`, `.opus`, `.m4a`, `.aac`), `SYS_AUDIO_OP (47)`, `libartan::audio_*`, File Manager `[AUD]`, Spotlight `/Music` indexing, and default `-device hda-duplex` in `build.ps1`.

### Phase 17 — Desktop Productivity Services & Artan UI 1.5 Experience (Completed)
- **Phase 17A — System Clipboard & Cross-App Drag-and-Drop (Completed):** Implemented kernel-backed 64 KiB UTF-8/file-path clipboard (`SYS_CLIPBOARD_SET`/`GET`, `clip` CLI) unified across Ring 0 `TextBox` and Ring 3 `libartan` / `Terminal` / `File Manager` / `Calculator` (`Ctrl+C`/`V`/`X`), plus `SYS_DND_BEGIN` / `SYS_DND_TAKE_DROP` and a floating frosted drag ghost badge supporting cross-window drag-and-drop (e.g. `File Manager` -> `Terminal`).
- **Phase 17B — Notification Center & Live Toast Banners (Completed):** Implemented the frosted-glass **Notification Center** drawer wired to the panel bell icon with unread/DND dot indicators (`kernel/src/ui/notifications.rs`: history, source/timestamp metadata, per-item/Clear All, Do Not Disturb mode), stacked sliding live Toast banners with TTL progress bars, Ring 3 `SYS_NOTIFY (44)` + `libartan::notify(...)`, and the `notify` shell command.
- **Phase 17C — Virtual Workspaces (`1–4`), Window Snapping, Snap Layouts Flyout & Always-on-Top (Completed):** Added Artan 1.0 `( (1) 2 3 4 )` top-bar workspace capsule (click, scroll wheel, `Super/Alt+1..4`, `+Shift` move window, active window dots), live frosted edge/corner drag snap preview + `Super`/`Ctrl+Alt+Arrow` half/quarter/max snapping (`SnapZone`), Windows 11–style 2×2 **Maximize-Hover Snap Layouts Flyout** (`snap_flyout.rs`: `50/50`, `66/34`, `50/25/25`, 4-way grid), `PIN`-badged **Always on Top**, titlebar right-click Window Actions menu, and `ws`/`snap` CLI commands.
- **Phase 17D — Global Search (Spotlight), Native Video Support & Artan Capture (`capture.artapp`) Floating Top Bar (Completed):** Added pure-integer inline math evaluation (`256*4` -> `= 1024`, Enter copies to clipboard + toast), quick system actions, and live user VFS file/video search in the Launcher; zero-dependency pure-Rust RGB24 PNG encoder (`png_encode.rs`), Baseline 4:2:0 JPEG encoder (`jpeg_encode.rs`), and multi-format kernel video engine (`kernel/src/video/`: `.avi` MJPG/RGB mux+demux, `.mjpeg`/`.mjpg`, `.y4m`, `.artvid`, `.mp4`/`.mov`/`.mkv`/`.webm` metadata probing); standalone frameless Ring 3 **Artan Capture (`capture.artapp`)** floating top toolbar launched directly by `PrintScreen` (`PrtSc`) offering Camera (PNG) vs Video Recorder (`.avi`), Full Screen vs Select Region, live recording `● REC | Stop` bar, and `SYS_CAPTURE_CTL`/`SYS_VIDEO_OP` syscalls.
- **Phase 17E — Desktop Shortcut Sync with `/Artan/Users/<user>/Desktop` & `.artcut` Format (Completed):** Added zero-alloc `shared/src/artcut.rs` `.artcut` shortcut parser/serializer, automatic seeding of default `.artcut` files in `/Artan/Users/<user>/Desktop/`, live rendering of real files, folders, and `.artcut` shortcuts on `DesktopSurface` synced in O(1) via `fs::desktop_dir_generation()`, Desktop right-click `New Folder` / `Take Screenshot`, and `[CUT]` direct `.artcut` launching in **File Manager**.

### Phase 18 — Full TCP/IP Stack, Cryptography & Online Services (18A–18B Completed)
- **Phase 18A — Stateful TCP, DNS Resolver, Additional NICs & Socket API (Completed):** Full stateful RFC 793/1122 TCP engine (`kernel/src/drivers/net/tcp.rs`: 3-way handshake, `64 KiB` sliding RX window, out-of-order reassembly, `1400 B` MSS chunking, exponential-backoff RTO retransmission), TTL-cached RFC 1035 DNS resolver (`dns.rs`), **VirtIO-Net (`virtio_net.rs`)** & **Realtek `RTL8139/RTL8169/8168` (`rtl81xx.rs`)** DMA NIC drivers behind a unified `NicBackend`, automatic TCP cleanup on process exit, Ring 3 `SYS_NET_OP (50)` syscall, and `sdk/libartan/src/net.rs` (`TcpStream`, `resolve`, `udp_exchange`, `http_get`, `ntp_sync`).
- **Phase 18B — Pure-Rust Cryptography, TLS 1.3 / HTTPS, SNTP & Ed25519 Package Signing (Completed):** Zero-dependency `#![no_std]` crypto suite (`kernel/src/crypto/`: FIPS 180-4 `SHA-256`/`SHA-512` + `HMAC`/`HKDF`, RFC 8439 `ChaCha20-Poly1305` AEAD, FIPS 197 + NIST SP 800-38D `AES-128-GCM` AEAD, RFC 7748 `X25519` ECDHE, RFC 8032 `Ed25519` sign/verify, `RDRAND`/`RDTSC`/HPET-seeded ChaCha20 CSPRNG, and boot-time RFC/NIST self-tests); full RFC 8446 **TLS 1.3 client** (`tls.rs`: `TLS_CHACHA20_POLY1305_SHA256` & `TLS_AES_128_GCM_SHA256`, SNI, X.509 CN extraction) and **HTTP/1.1 + HTTPS client** (`http.rs`: chunked + redirects); **SNTP (`UDP/123`)** clock synchronization (`ntp.rs`); `.artapp` `section_kind::SIGNATURE (7)` + `ARTAPP_FLAG_SIGNED` Ed25519 signing (`pkg_sign.rs`, `artapp_packer.py`, `ArtAppPacker.cs`, `/Data/System/trusted_keys.cfg`); and `dns` / `ntp` / `curl` / `crypto` shell commands.
- **Phase 18C — Artan App Store (`Artan Store`) & System Updater (Planned):** Browse, verify signatures, install, update, and uninstall `.artapp` packages alongside an integrated updater wired into `/Data/System/pending_update.cfg`.

### Phase 19 — Artan UI Rich Kit, Custom Window Chrome & Native `.artapp` Ecosystem (Completed)
- **Phase 19A — Modular Artan UI Kit, Hideable Title Bars (CSD), Free-Area Window Dragging & Custom Cursors (Completed):**
  - **Hideable Window Title Bars (CSD):** Added `win_flags::HIDE_TITLEBAR (1 << 5)`, rounded CSD client clipping (`blit_argb_buffer_rounded`), full 8-way resize + Dockbar/Alt-Tab retention, and `1920×1080` / `12 MiB` SHM window sizing.
  - **SDK Free-Area Window Dragging & Cursors:** Implemented `SYS_WIN_CTL (48)` (`BEGIN_DRAG`, `MINIMIZE`, `TOGGLE_MAXIMIZE`, `CLOSE`, `SET_CURSOR`, `TOGGLE_ALWAYS_ON_TOP`, `OPEN_WINDOW_MENU`), dynamic `IBeam`/`Hand` cursor bitmaps, `SYS_IMAGE_OP (49)` 8-format image decoding + animated GIF/WebP frame cache, and declarative `CsdState` / `DragRegionState`.
  - **Unified Cross-Ring Artan UI Framework (`artan-ui/`):** Removed `kernel/src/ui/kit/` completely; consolidated theming (`ThemeMode`/`Theme`), integer animation engine (`animation.rs`), 61-icon vector pack (`icons.rs`), `UiContext`, and all UI components (`button`, `card`, `label`, `layout`, `toggle`, `progressbar`, `tabbar`, `scrollview`, `listview`, `tableview`, `textinput`, `textbox`, `textview`, `contextmenu`, `dialog`, `modal`, `toast`, `snapflyout`, `imageview`) into the single **`artan-ui`** crate shared by Ring 0 shell features (`kernel/src/ui/bridge.rs` → `KernelPainter`) and Ring 3 `.artapp` apps (`sdk/libartan-ui` → `Canvas: UiPainter`).
- **Phase 19B — New Everyday `.artapp` Applications (Completed):**
  - Retired legacy `note.artapp`; built 6 new CSD + TR/EN `.artloc` native apps: **Artan Notepad (`notepad.artapp`)**, **Artan Photos (`photos.artapp`)**, **Artan Clock (`clock.artapp`)**, **Artan Video Player (`video.artapp`)**, **Artan Media Player (`media.artapp`)**, and zero-dependency TAR + ZIP/DEFLATE **Artan Archive Manager (`archive.artapp`)**.
- **Phase 19C — Rebuild Existing Built-In System Apps (Artan UI CSD) (Completed):** Rebuilt **Settings (`settings.artapp` — including live Display Resolution & Audio tab)**, **Terminal (`terminal.artapp`)**, **File Manager (`filemanager.artapp`)**, and **Device Manager (`devices.artapp`)** with Artan UI CSD headers/tabs, free-area dragging, and frosted-glass widgets.
- **Phase 19D — File Type Associations (MIME / Extension Routing) (Completed):** Wired unified extension launch routing across Desktop (`OpenVfsPath`), Spotlight, **File Manager**, and shell `open <path>` (`notepad.artapp`, `photos.artapp`, `video.artapp`, `media.artapp`, `archive.artapp`, and `.artapp`/`.artcut`).

### Phase 20 — Multi-Filesystem (`AFS`, `FAT32`, `NTFS`, `ext4`), Capability Security & Release `1.0.0.2701` (Completed)
- **Phase 20A — Native Journaled `AFS v1` + `FAT32` + `NTFS` + `ext4` & POSIX Permissions (Completed):**
  - **Unified Partition/Block Layer (`kernel/src/fs/block.rs`):** Controller-independent block I/O across AHCI SATA, PCIe NVMe, Legacy ATA/IDE, Live RAM, and loopback `.img` files with automatic MBR / 128-entry GPT / superfloppy scanning and live filesystem signature probing (`ARTANFS1`, `FAT12/16/32`, `NTFS    `, `0xEF53`).
  - **Artan File System v1 (`AFS` — `kernel/src/fs/afs.rs`):** Custom 4 KiB-block journaled filesystem featuring primary + backup CRC32 superblocks, crash-safe **Write-Ahead Log (`AFSJRNL1`)** with automatic mount-time replay, 8 direct + 255 indirect extents, 128-byte inline small-file & fast-symlink storage, per-inode CRC32 checksums, POSIX `mode`/`uid`/`gid`, `mkfs afs`, and `fsck afs`.
  - **Multi-Volume `FAT12/16/32` (`fat_vol.rs`), Native `NTFS 3.x` (`ntfs.rs`) & `ext4` (`ext4.rs`):** Automatic mounting of secondary partitions under `/Volumes/<label>`; full R/W + LFN + FSInfo **FAT32**, `$MFT` + USA fixup + `$INDEX_ROOT`/`$INDEX_ALLOCATION` B-tree + resident/non-resident multi-run **NTFS 3.x** (safe R/O), and Extent Tree (`0xF30A`) + legacy blocks + fast symlinks + POSIX R/W **ext4**; plus `mount`, `unmount`, `mkfs`, `fsck afs`, `stat`, `chmod`, `chown`, and `ln -s` shell commands.
- **Phase 20B — App Capability Sandbox & Memory Hardening (Completed):** `.artapp` manifest `AppCapabilities` syscall enforcement (`/Data/Apps/{app.id}` + `/Data/Logs/{app.id}` + `/Data/Temp` sandbox, `storage.write`, `network`, `audio`, `capture`, `process`, `shell.exec`), CSPRNG-seeded **Ring 3 ASLR** (randomized stack/heap/SHM bases), per-task unmapped **4 KiB Hardware Stack Guard Pages** (both Ring 3 user stacks and `0xFFFF_FFFF_B000_0000` guarded kernel stack pool), strict **`W^X`** (`ELF` + `vmm::map_user_page_in` rejection), and `secinfo` / `caps` diagnostics.
- **Phase 20C — Version Standardization (`1.0.0.2701`) & Live Multi-FS Verification (Completed):** Standardized `artan_shared::ARTAN_OS_VERSION` / `ARTAN_KERNEL_VERSION`, kernel boot/About/locale catalogs, and all 18 `.artapp` manifests to **`1.0.0.2701`** (`ver`/`uname`); live QEMU verification of simultaneous `AFS`, `FAT32`, `NTFS`, and `ext4` partitions, WAL crash recovery, ASLR, and capability isolation (`docs/*/20-afs-multifs-and-security.md`).

### Phase 21 — Modular `.artdrv` Driver Architecture, Kernel Driver Manager & Driver SDK (Completed)
- **`.artdrv` v1 Binary Container & Ed25519 Trust Chain (Completed):** Added `shared/src/artdrv.rs` (`ARTDRV\0\x01`, CRC32, `MANIFEST`/`ELF64`/`FIRMWARE`/`CONFIG`/`SIGNATURE`), `ARTDRV-ED25519-V1\0` signature verification (`pkg_sign.rs`), and bit-identical `scripts/lib/artdrv_packer.py` / `scripts/dotnet/ArtDrvPacker.cs` plus standalone `scripts/build-drv.{py,ps1,bat,sh}` tooling.
- **Kernel Driver Manager & Least-Privilege Hardware Sandbox (`SYS_DRV_OP = 51`) (Completed):** Added automatic discovery & boot autoloading from `/System/Drivers/*.artdrv` (System) and `/Artan/Drivers/*.artdrv` (3rd-Party), per-PID PCI/BAR MMIO/contiguous `< 4 GiB` DMA/whitelisted I/O port/firmware grants, automatic exit/crash reclamation, `drv <list|info|verify|load|unload|install|scan>` CLI, and Device Manager integration.
- **Official Driver SDK (`sdk/libartan-drv`), Hybrid System `.artdrv` Drivers & System Service Protection (Completed):** Built `ArtanDriver`, `DriverContext`, `MmioRegion`, RAII `DmaBuffer`, `driver_main!`, and Class Bridge RPCs (`PUBLISH_STATE`/`POLL_WORK`/`COMPLETE_WORK`/`GET_PCI_IO_BAR`); migrated 9 system drivers out of Ring 0 (`bluetooth`, `battery`, `gpu`, `display_modeset`, `audio_hda`, `net_e1000`, `net_virtio`, `net_rtl81xx`, `usb_xhci`) alongside `sys_telemetry.artdrv` & 3rd-party `sample_vendor_gpu.artdrv`, retired static `loaded.txt`, added direct-kill service protection (`SYSCALL_ERR_PROTECTED` + warning toast), `service <list|start|stop|restart>` CLI, and **System Monitor (`monitor.artapp`)** **Processes (`[SVC]`, protection modal) + Services (`Start`/`Stop`/`Restart`)** management (`docs/dev/DRIVER_SDK_GUIDE.md`, `docs/en/21-driver-architecture-artdrv.md`).

### Phase 22 — Hybrid Desktop Shell Architecture (`desktop.artapp` & `shell.artapp`) & Artan Sans Typography (Completed)
- **Stage 1 & Stage A — Layer-Shell Protocol (`SYS_SHELL_OP = 52`), Shell Watchdog & Ring 3 `desktop.artapp` (Completed):** Kept high-speed Compositor (`blur`/shadows/dirty-rect), `WindowManager`, `BootSplash`, and `LockScreen` in Ring 0 while migrating the interactive Layer 1 Desktop Workspace (`.artcut` + `/Desktop` O(1) sync, marquee multi-selection, group icon dragging, `Enter`/`Delete`/`Ctrl+A`, native right-click menu, live WorkArea/theme/locale updates, and Ring 3 `/System/ui/Icons/*.png` vector icon caching) into isolated `/System/Apps/desktop.artapp` (`LAYER_BACKGROUND`, `AppCapabilities::SYSTEM_SHELL`) (`docs/en/22-hybrid-desktop-shell.md`).
- **Stage B — Ring 3 Panel / Dockbar, 2-Mode Launcher/Spotlight, Grouped Window Previews & Popups (`shell.artapp`) (Completed):** Migrated the Top Status Bar, floating Dockbar (horizontal drag-reorder, unified pinned+running indicators, same-app multi-window icon grouping with side-by-side live multi-window preview cards, workspace capsule), 2-mode Start Menu + pure-integer Spotlight search (`256*4` + VFS file search), Quick Settings (2×3 toggles + draggable Volume/Brightness sliders), Calendar, and Notification Center / live Toasts into isolated `/System/Apps/shell.artapp` (`LAYER_PANEL`) with Ring 0 real frosted-glass blur & subrect-clipped blitting via `SET_REGIONS` (`ShellRegion`), independent `[SVC]` kill protection, and `shell [desktop|panel] <status|start|stop|restart|crash-test>` Watchdog recovery.
- **Stage C — 5-Weight Modern `Artan Sans` Font Family, System-Wide Font Scaling & 50 FPS Lock-Free Boot Animation (Completed):** Retired legacy bitmap font profiles in favor of the custom soft-rounded 5-weight **Artan Sans** TrueType family (`Light`, `Regular`, `Medium`, `SemiBold`, `Bold` — SIL OFL 1.1, full Turkish UTF-8 + `₺`/`✓`) as the system default; added persistent system-wide **Font Size (`Small` / `Medium` / `Large` / `Extra Large`)** in `/Data/System/font.cfg` with live `WIN_EVENT_FONT_CHANGED` scaling across Ring 0 and Ring 3; embedded `ArtanSans.ttf` + `artan-icon.png` directly into the kernel for zero-jump Frame #1 rendering; and introduced a lock-free **50 FPS IRQ0 background boot spinner** eliminating pauses during early driver/app loading.

---

## Next-Generation Development Plan (Phase 23 – Phase 26 & Final Delivery)

### Phase 23 — Desktop Productivity 2.0, Multi-Stream Media & Personalization (Planned)
- **Phase 23A — Trash / Recycle Bin, Enhanced File Manager & Smart Terminal:** Per-user `/Artan/Users/<user>/.Trash` **Trash** (Desktop icon, restore, empty); File Manager image thumbnails, in-folder live search, multi-select, and copy/cut/paste progress feedback; Terminal POSIX-style pipes & redirection (`cmd1 | cmd2`, `>`, `>>`), `Tab` auto-completion, and persistent command history.
- **Phase 23B — Pure-Rust Real MP3 / Ogg Vorbis Decoders, Multi-Stream Audio Mixer & Microphone Input:** Upgrade `.mp3` (MPEG-1 Layer III) and `.ogg` (Vorbis) from metadata probers to full fixed-point playable decoders; add a kernel software PCM mixer enabling simultaneous multi-app audio streams with per-app volume sliders in Quick Settings / Settings; add Intel HDA microphone capture (integrating live voice/audio recording into `capture.artapp`).
- **Phase 23C — Theme Studio (`.arttheme`), Custom Accent Colors & VirtIO-GPU 2D `.artdrv`:** Custom accent color picker, shareable `.arttheme` theme packages, and timed wallpaper slideshow in Settings; hardware-cursor, fast-scanout **VirtIO-GPU 2D (`1AF4:1050`)** `.artdrv` display driver laying the groundwork for multi-monitor support.

### Phase 24 — Secure Web Engine, Artan Browser & Artan Store Ecosystem (Planned)
- **Phase 24A — Full TLS 1.3 Certificate Chain Verification, IPv6 & Network Manager UI:** Embedded Root CA trust store (`/System/Security/roots.ca`) with pure-Rust `RSA-PSS` / `ECDSA P-256` X.509 chain, SAN hostname, and expiry validation; IPv6 stack (NDP/SLAAC + ICMPv6); dedicated **Network Manager** settings panel and Quick Settings Ethernet/Wi-Fi diagnostics drawer.
- **Phase 24B — Zero-Dependency Artan Web Browser (`browser.artapp`):** Native browser built on a pure-Rust HTML5 tokenizer, DOM tree, and CSS Block/Flexbox layout engine (`artan-web`) inside an Artan UI CSD Chrome-style multi-tab window, supporting TLS 1.3 HTTPS browsing, inline images (`PNG`/`JPEG`/`WebP`/`GIF`), hyperlinks, basic forms, bookmarks, and history.
- **Phase 24C (Phase 18C) — Artan App Store (`store.artapp`) & OTA System Updater:** Online/local `.artapp` & `.artdrv` catalog over verified HTTPS, Ed25519 signature verification against `/Data/System/trusted_keys.cfg`, 1-click install/update/uninstall with progress feedback, and seamless reboot handoff into the Phase 15B System Update Screen (`/Data/System/pending_update.cfg`).

### Phase 25 — True Multi-Core SMP Scheduler, USB Storage & Security 2.0 (Planned)
- **Phase 25A — True Multi-Core AP Scheduler & Hardware Security Hardening:** Per-CPU runqueues with work stealing so Ring 3 apps and kernel jobs execute truly in parallel across all AP cores; `CR4.SMEP`/`SMAP` CPU hardening and `FSGSBASE` thread-local storage; **Interactive Runtime Permission Prompts** asking user consent before apps access `network`, `storage.write`, `audio`, or `capture`; optional `ChaCha20-Poly1305` **Encrypted AFS Home Vault**.
- **Phase 25B — Hot-Plug USB Mass Storage (BOT/UAS) & Real ACPI Hardware Telemetry:** Plug-and-play USB flash drives over `usb_xhci` (`SCSI Bulk-Only Transport` / `UAS`) auto-mounted under `/Volumes/USB*` with a safe-eject tray control; real ACPI AML `_BST`/`_BIF`/`_TMP` battery percentage and CPU thermal readings; groundwork for USB Audio / USB Webcam (UVC).

### Phase 26 — Developer Ecosystem, Automation & WebAssembly (WASI) Sandbox (Planned)
- **Phase 26A — Artan Scripting Engine (`.artsh`) & Scheduled Task Daemon (`artand`):** Lightweight shell scripting language (variables, conditionals, loops, exit codes) plus a background cron/startup job scheduler managed from System Monitor's Services tab.
- **Phase 26B — Artan Code (`code.artapp`) & Live UI / Performance Profiler:** CSD developer code editor with syntax highlighting (Rust, C, JSON, Markdown, `.artloc`), folder tree, split tabs, and integrated terminal; live **Artan Profiler** visualizing compositor FPS, dirty-rect heatmaps, IPC latency, and heap usage, plus `artan-sdk new` project scaffolding CLI.
- **Phase 26C — Portable WebAssembly / WASI Runtime (`artan-wasm`):** Zero-dependency pure-Rust `Wasm MVP + WASI preview1` bytecode interpreter wired into the `.artapp` launcher so portable third-party CLI tools, utilities, and mini-games run safely without recompiling for bare-metal `x86_64-unknown-none`.

---

## Suggested Priority Order

| Priority | Target | Why It Matters |
| --- | --- | --- |
| **1 (Completed)** | **Phase 16D (Dirty-Rect FPS)** + **Phase 17A–17E (Clipboard/DnD, Notifications, Workspaces/Snap Layouts, Spotlight/PNG, `.artcut` Desktop Sync)** | Completed — all Phase 17 desktop productivity services, partial dirty-rect compositing, and live Desktop folder sync are live. |
| **2 (Completed)** | **Phase 16A–16D (True SMP/APIC/HPET, USB xHCI/HID Tablet, NVMe/ATA-IDE/GPT, Multi-Res & HDA/AC'97 DMA Audio)** | Completed — 4+ core SMP, APIC/HPET, seamless USB Tablet, direct AHCI/NVMe/ATA-IDE persistent root boot, live `1024×768–1920×1080` modesetting, and hardware DMA audio. |
| **3 (Completed)** | **Phase 19A (Artan UI Kit + CSD Titlebar + Free-Area Drag)** + **Phase 19B–19D (New & Rebuilt Apps, MIME)** | Completed — Chrome-style CSD windows, free-area dragging, 6 new daily apps (`notepad`, `photos`, `clock`, `video`, `media`, `archive`), rebuilt 4 system apps, and system-wide MIME associations are live. |
| **4 (Completed)** | **Phase 18A–18B (TCP/DNS/NIC/TLS 1.3/Ed25519)** + **Phase 20A–20C (`AFS`/`FAT32`/`NTFS`/`ext4`, Capabilities/ASLR/`W^X`, `1.0.0.2701`)** + **Phase 21 (`.artdrv`)** + **Phase 22 (Hybrid Shell & `Artan Sans`)** | Completed — full internet/TLS 1.3/Ed25519, multi-FS, memory hardening, `.artdrv` driver ecosystem, Ring 3 hybrid shell (`desktop.artapp` + `shell.artapp`), 5-weight `Artan Sans`, and 50 FPS boot animation are live. |
| **5 (Recommended Next)** | **Phase 23 — Desktop Productivity 2.0, Multi-Stream Media & Personalization (23A–23C)** | Highest day-to-day polish impact: Trash, File Manager thumbnails/search, Terminal pipes/tab-complete, playable MP3/Vorbis + multi-stream audio mixer, custom accent/theme studio, and VirtIO-GPU 2D `.artdrv`. |
| **6** | **Phase 24 — Secure Web Engine, Artan Browser (`browser.artapp`) & Artan Store (`store.artapp` / 18C)** | Hardens HTTPS with full TLS 1.3 CA chain validation, delivers Artan OS's first native web browser, and unlocks the signed App/Driver Store + OTA updater. |
| **7** | **Phase 25 — True Multi-Core SMP Scheduler, USB Storage (BOT/UAS) & Security 2.0** | Real parallel multi-core performance, plug-and-play USB flash drives, real ACPI battery/thermal sensors, interactive runtime permission prompts, and encrypted `AFS` home vaults. |
| **8** | **Phase 26 — Developer Ecosystem (`code.artapp`, Profiler), `.artsh` Automation & `artan-wasm` (WASI)** | Complete on-OS coding workflow, live performance profiling, task automation, and a portable WebAssembly 3rd-party app ecosystem. |
| **9 (Final Stage)** | **Phase 15E — Graphical Artan OS Installer, OOBE & Hybrid USB Image (`isohybrid`)** | Scheduled last per prior decision: once core features mature, deliver 1-click bare-metal disk installation, first-boot OOBE setup, and bootable hybrid USB deployment. |
