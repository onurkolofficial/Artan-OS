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
- Zero-dependency, pure-integer `#![no_std]` **8-format image codec suite (`kernel/src/ui/image/`)**: **PNG** (Zlib/DEFLATE), **JPEG** (Baseline `SOF0` + Progressive `SOF2`), **GIF** (`GIF87a/89a` LZW + multi-frame `AnimatedImage`), **WebP** (Lossless `VP8L` RFC 9649 + Lossy `VP8 ` RFC 6386 + `VP8X`/`ALPH`/`ANMF`), **BMP** (`CORE`–`V5`, `RLE8`/`RLE4`/`BITFIELDS`), **ICO/CUR**, **TGA** (raw/RLE), and **PNM (`P1`–`P6`)** with alpha-weighted smooth (`scale_smooth`) and Catmull-Rom bicubic (`scale_cover`) resampling.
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

## Future Development Plan (Phase 16 – Phase 20)

### Phase 16 — Real Hardware, True Multi-Core (SMP) & Hypervisor Enablement (Planned)
- **Phase 16A — True SMP, Local APIC / I/O APIC & High-Precision Timers:** Migrate from legacy dual 8259A PIC + 100 Hz PIT to Local APIC, I/O APIC, and HPET/LAPIC timers; wake Application Processors via `INIT-SIPI-SIPI`, per-CPU GDT/TSS/stacks, and genuine multi-core task scheduling.
- **Phase 16B — USB HID (xHCI / EHCI) Keyboard, Mouse & Absolute Pointer (`USB Tablet`):** Native USB HID driver enabling real laptops/PCs and seamless, uncaptured mouse pointer support (`USB Tablet`) in VirtualBox and QEMU.
- **Phase 16C — Storage Expansion (NVMe I/O, ATA/IDE & Large FAT32/GPT Disks):** Full NVMe Admin/I/O submission & completion queues for modern SSDs, VirtualBox default `PIIX4` IDE hard-disk support, and persistent `> 2 GiB` GPT + FAT32 partitions.
- **Phase 16D — High-FPS Graphics (Dirty-Rect Completed), Multi-Resolution & Hardware DMA Audio (In Progress):**
  - **Completed (Dirty-Rect Partial Blitting & 64-Bit Diff):** Added zero-alloc 16-rect `DirtyRegion` coalescing in `Compositor`, 64-bit (`u64`) two-pixel-at-a-time VRAM diff scanning, localized O(1) cursor & clock-bar repaints (`render_clock_bar_only`), eliminated idle 10 Hz full-screen redraws, and added live `perf [dirty on|off]` telemetry.
  - **Planned:** Runtime display resolution switching (`1280×720`, `1600×900`, `1920×1080`, VMSVGA/VirtIO-GPU) and Intel HDA / AC'97 DMA PCM audio playback.

### Phase 17 — Desktop Productivity Services & Artan UI 1.5 Experience (In Progress)
- **Phase 17A — System Clipboard & Cross-App Drag-and-Drop (Completed):** Implemented kernel-backed 64 KiB UTF-8/file-path clipboard (`SYS_CLIPBOARD_SET`/`GET`, `clip` CLI) unified across Ring 0 `TextBox` and Ring 3 `libartan` / `Terminal` / `File Manager` / `Calculator` (`Ctrl+C`/`V`/`X`), plus `SYS_DND_BEGIN` / `SYS_DND_TAKE_DROP` and a floating frosted drag ghost badge supporting cross-window drag-and-drop (e.g. `File Manager` -> `Terminal`).
- **Phase 17B — Notification Center & Live Toast Banners:** Persistent frosted-glass **Notification Center** drawer wired to the panel bell icon, sliding toast notifications, `SYS_NOTIFY` Ring 3 syscall, and Do Not Disturb mode.
- **Phase 17C — Virtual Workspaces (`1–4`), Window Snapping & Always-on-Top (Completed):** Added Artan 1.0 `( (1) 2 3 4 )` top-bar workspace capsule (click, scroll wheel, `Super/Alt+1..4`, `+Shift` move window, active window dots), live frosted edge/corner drag snap preview + `Super`/`Ctrl+Alt+Arrow` half/quarter/max snapping (`SnapZone`), `PIN`-badged **Always on Top**, titlebar right-click Window Actions context menu, and `ws`/`snap` CLI commands.
- **Phase 17D — Global Search (Spotlight) & Screenshot Utility:** Unified search in the Launcher spanning apps, files, settings pages, and inline math evaluation; `PrintScreen` / region capture saving PNG directly to `/Artan/Users/<user>/Pictures/`.
- **Phase 17E — Desktop Shortcut Sync with `/Artan/Users/<user>/Desktop` & `.artcut` Format:** Two-way live synchronization between `DesktopSurface` icons and the active user's real `/Artan/Users/<user>/Desktop/` directory — rendering real files, folders, and standardized **`.artcut`** (Artan Shortcut) launcher files with live sync to File Manager (create, rename, delete, move).

### Phase 18 — Full TCP/IP Stack, Cryptography & Online Services (Planned)
- **Phase 18A — Stateful TCP, DNS Resolver, Additional NICs & Socket API:** Full stateful TCP in `drivers/net/` (handshake, sliding window, retransmission), DNS client, `VirtIO-Net` & `Realtek RTL8139/8169` NIC drivers, and Ring 3 `SYS_NET_*` / `libartan::net` sockets.
- **Phase 18B — Pure-Rust Cryptography, TLS 1.3 / HTTPS & Package Signing:** `#![no_std]` SHA-256, ChaCha20-Poly1305/AES-GCM, X25519, and Ed25519 powering HTTPS, automatic NTP time sync, and cryptographically signed `.artapp` packages & OS updates.
- **Phase 18C — Artan App Store (`Artan Store`) & System Updater:** Browse, verify signatures, install, update, and uninstall `.artapp` packages alongside an integrated updater wired into `/Data/System/pending_update.cfg`.

### Phase 19 — Developer SDK v2, Custom Window Chrome & Native `.artapp` Ecosystem (Planned)
- **Phase 19A — `libartan-ui` v2, Hideable Title Bars (CSD), Free-Area Window Dragging & Custom Cursors:**
  - **Hideable Window Title Bars (CSD):** Window Manager & `WinCreateDesc` flags (`WIN_FLAG_HIDE_TITLEBAR`) allowing apps to hide the system title bar and render their own custom chrome/tab bar (Google Chrome–style client-side decorations).
  - **SDK Free-Area Window Dragging:** `SYS_WIN_BEGIN_DRAG` and declarative `libartan-ui` drag-region support so windows can be dragged from designated empty surfaces or custom headers inside an app, not only from the system title bar.
  - **Rich Widgets & Cursors:** Full Ring 3 toolkit parity with `ScrollView`, `Table`/`TreeView`, `ContextMenu`, `ModalDialog`, `ImageView` (8 image formats), undo/redo `RichTextBox`, in-app hover/press animations, and dynamic cursor shapes (I-beam, resize arrows, pointer hand).
- **Phase 19B — New Everyday `.artapp` Applications:**
  - **Artan Photos (`photos.artapp`):** Viewer for PNG/JPEG/animated GIF/WebP/BMP/ICO/TGA/PNM with zoom, pan, slideshow, and one-click "Set as Wallpaper".
  - **Artan Text Editor (`editor.artapp`):** Multi-tab UTF-8 editor with line numbers, Find/Replace, and Open/Save file dialogs.
  - **Artan Clock (`clock.artapp`)** (world clock, stopwatch, timer, alarms) and **Artan Archive Manager (`archive.artapp`)** (ZIP/TAR/DEFLATE).
  - **Artan Media Player (`media.artapp`):** WAV/OGG audio playback via the Phase 16D PCM audio driver.
- **Phase 19C — Rebuild Existing Built-In System Apps (`libartan-ui` v2):** Rebuild the currently installed system applications — **Settings (`settings.artapp`)**, **Terminal (`terminal.artapp`)**, **File Manager (`filemanager.artapp`)**, and **Hardware / Device Manager (`devices.artapp`)** (plus companion built-in utilities) — from scratch on `libartan-ui` v2 with optional custom/hideable title bars, empty-area dragging, smooth animations, clipboard, and full localization.
- **Phase 19D — File Type Associations (MIME / Extension Routing):** Automatic launch routing (`.txt`/`.cfg` -> Editor, `.png`/`.jpg`/`.webp`/`.gif` -> Photos, `.artapp` -> Installer, `.zip` -> Archive Manager).

### Phase 20 — Journaled Filesystem, Capability Security & Release `1.0.0.2701` (Planned)
- **Phase 20A — Journaled Filesystem (`ArtanFS` / `ext4`) & Permissions:** Crash-resilient journaling filesystem overcoming FAT16/32 limits, with user/group ownership, access permissions, and symbolic links.
- **Phase 20B — App Capability Permissions & Memory Hardening:** `.artapp` manifest-declared permissions (`/Data/Apps/{id}` sandbox, network, audio, system settings), ASLR, thread stack guard pages, and strict `W^X` enforcement.
- **Phase 20C — Version Standardization (`1.0.0.2701`), Automated Regression Matrix & Release Readiness:** Unify **kernel version, OS system version, and all `.artapp` application versions to `1.0.0.2701`** across `shared`, `kernel`, `app.manifest`, About/Settings, and system diagnostics; automated QEMU + VirtualBox boot/UI/syscall regression suite, memory leak & FPS profiling, and real-hardware UEFI verification.

---

## Suggested Priority Order

| Priority | Target | Why It Matters |
| --- | --- | --- |
| **1 (Completed)** | **Phase 16D (Dirty-Rect FPS)** + **Phase 17A (Clipboard & DnD)** + **Phase 17C (Workspaces & Snapping)** | Completed — partial dirty-rect compositing, cross-app clipboard/DnD, 4 workspaces, and window snapping are live. |
| **2 (Hardware & VM)** | **Phase 16B (USB HID/Tablet)** + **Phase 16C (IDE/NVMe/FAT32)** + **Phase 17B/17D (Notifications & Search)** | Seamless uncaptured pointer in VirtualBox/real PCs, persistent IDE/NVMe storage, and complete desktop productivity services. |
| **3 (SDK & Apps)** | **Phase 19A (CSD Titlebar + Free-Area Drag + SDK v2)** + **Phase 19B–19D (New & Rebuilt Apps, MIME)** | Chrome-style custom window chrome, new daily apps, and modern rebuilds of Settings, Terminal, File Manager, and Device Manager. |
| **4 (Web & Security)** | **Phase 16A (SMP/APIC)** + **Phase 18 (TCP/DNS/TLS/Store)** + **Phase 20A–20C (`ArtanFS`, Security, `1.0.0.2701` Versioning)** | Multi-core scaling, internet connectivity, signed app store, and unified `1.0.0.2701` release hardening. |
| **5 (Final — Delivery)** | **Phase 15E (Graphical Artan OS Installer, OOBE & Hybrid USB Image)** | Built last once the entire kernel, apps, and `1.0.0.2701` release are finalized for end-user installation and real-hardware USB deployment. |
