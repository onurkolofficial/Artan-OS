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

### Phase 7A — Image Decoder (PNG/JPEG) & Artan UI Effects Engine (Completed)
- Zero-dependency `#![no_std]` **PNG** (Zlib/DEFLATE + 5 scanline filters + RGBA8888 alpha) and **JPEG** (Baseline `SOF0` + Progressive `SOF2` DCT, `4:2:0`/`4:4:4`) decoders with area-averaged smooth scaling (`scale_smooth`).
- **Artan UI Effects Engine (`effects.rs`):** O(1) sliding-window separable frosted-glass backdrop blur, alpha blending, multi-layer soft ambient drop shadows, rounded corners, and specular glass border profiles.
- Live `artan-icon.png` top-bar badge, live PNG/JPEG thumbnail preview inside **File Manager**, and `imginfo` / `fx` shell commands.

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
- **Phase 15B — Boot Animation, System Update Screen & Welcome Greeting Screen (Completed):** Built double-buffered radial-glow **Artan OS Boot Splash Animation** (`kernel/src/ui/boot_splash.rs`: 8-dot orbital spinner, shimmering live milestone progress bar, interactive `[F8] Safe Mode` / `[F9] Kernel Recovery` bar, and live Safe Mode banner), future-ready offline **System Update Installation Screen** (`/Data/System/pending_update.cfg` -> `/Data/Logs/last_update.log`), TrueType + `.artloc`-localized frosted **Welcome Greeting Screen** (`Welcome, {user}`), and the `bootscreen` preview/staging shell command.
- **Phase 15C — Full-Screen Corner-Widget Lock Screen & Multi-User Session Manager (Completed):** Privacy-first full-screen **Lock & Sign-In Screen** rendered strictly over the pure desktop wallpaper with zero open apps visible underneath (`kernel/src/ui/lock_screen.rs`: top-left brand/status pill, top-right interactive Language/Keyboard/Theme switchers + Wi-Fi/Audio/Battery telemetry, bottom-left large TrueType clock & localized date card, bottom-right local Account Switcher & Restart/Shut Down pod, center frosted-glass avatar auth card), plus full **Sign Out (`logout`) / Sign In / Switch User (`switchuser`)** session management (clean window & Ring 3 task teardown, per-user `/Artan/Users/<user>/desktop.cfg` & `desktop_icons.cfg` profiles, `/Data/System/session.cfg` with optional boot sign-in screen, session Welcome greeting, and Start Menu / Context Menu / Settings / Shell integration).
- **Phase 15D — Artan OS Installer & Bootable ISO/USB Image (Planned):** Graphical **Artan OS Installer** and bootable live USB/ISO image generation for real hardware.
