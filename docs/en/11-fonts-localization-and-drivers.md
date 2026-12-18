# Phases 11–13I: Fonts, Localization, Hardware Drivers & Canonical Constants

This document covers **Phase 11** (TrueType + UTF-8 Typography), **Phase 12** (Timezones, Date/Time Formats, Keyboard Layouts, `.artloc` `i18n`), **Phases 13A–13I** (Hardware Drivers & Device Manager), and the **Kernel-Wide Canonical Constants Architecture (`kernel/src/constants.rs`)**.

## 1. Phase 11 — TrueType (`.ttf`) & Full Turkish UTF-8 Typography
- **`kernel/src/ttf.rs` & `kernel/src/font.rs`:** Zero-dependency pure-integer TrueType (`.ttf`) rasterizer (`/System/Fonts/{LiberationSans,LiberationSansBold,LiberationSerif,LiberationMono,Carlito}.ttf`) backed by a crisp native `8x16` fallback supporting full ASCII, Turkish UTF-8 (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`), and UI/currency symbols (`•, °, ₺, €, —, ×, ✓`).
- Classic family aliases (`arial`, `times`, `tahoma`, `calibri`, `courier`, `consolas`) and built-in `Artan Sans`/`Artan Mono`/`Artan Bold` profiles are governed via `SYSTEM.FONT.*` (`/Data/System/font.cfg`, `font [list|set <id>]`).

## 2. Phases 12 & 14F — Timezones, Date Formats, Keyboard Layouts & `.artloc` `i18n`
- **`kernel/src/drivers/rtc.rs`:** 7 regional timezone presets, selectable `DD.MM.YYYY` (`dmy`), `YYYY-MM-DD` (`ymd`), and `MM/DD/YYYY` (`mdy`) date formats, and `24h` / `12h` clock formats (`PATH.CFG.CLOCK` = `/Data/System/clock.cfg`, `DRIVER.CLOCK.*`, `tz`, `datefmt`).
- **`kernel/src/drivers/keyboard.rs`:** 32-bit Unicode ring buffer supporting live **Turkish Q (`trq`)**, **Turkish F (`trf`, TS 2117)**, and **US QWERTY (`us`)** layouts (`Alt+Shift`, `kbd <trq|trf|us>`, `PATH.CFG.INPUT` = `/Data/System/input.cfg`, `DRIVER.KEYBOARD.*`).
- **`kernel/src/i18n.rs` & `shared/src/artloc.rs`:** Live `.artloc` v1 catalog loader dynamically discovering `/System/Languages/{en-US,tr-TR}.artloc` with `en-US` fallback and `{placeholder}` formatting (`lang [list|set <code>|next]`, `PATH.CFG.LOCALE` = `/Data/System/locale.cfg`, `SYSTEM.LOCALE.*`). Live switches broadcast `WIN_EVENT_LANG_CHANGED` to every Ring 3 app.

## 3. Phases 13A–13I — Hardware Drivers & Ring 3 Device Manager
| Phase | Module | Hardware / Capabilities | Constants Namespace / Commands |
| :--- | :--- | :--- | :--- |
| **13A** | `drivers/net/{mod,e1000}.rs` | PCI Intel `e1000` DMA + Ethernet/ARP/IPv4/ICMP/UDP/DHCP/TCP + Wi-Fi profile | `DRIVER.NET.*` — `net`, `ifconfig`, `dhcp`, `ping` |
| **13B** | `drivers/audio.rs` | PCI Intel HDA MMIO / AC'97 + 8254 PIT Ch2 PC Speaker + master mixer | `DRIVER.AUDIO.*` — `audio`, `vol` |
| **13C** | `drivers/bluetooth.rs` | PCI/USB Bluetooth HCI probe, power/discoverable & paired device store | `DRIVER.BLUETOOTH.*` — `bt` |
| **13D** | `drivers/battery.rs` | ACPI EC (`0x66`) power probe, persistent power profiles & **Power Saver FX override** | `DRIVER.POWER.*` — `battery`, `power` |
| **13E** | `drivers/display.rs` | UEFI GOP geometry, live brightness (`40..100%`) & Night Light filter | `DRIVER.DISPLAY.*` — `display` |
| **13F** | `drivers/gpu.rs` | PCI Display/GPU (`0x03`) enumeration, BAR0 VRAM & IRQ inventory | `DRIVER.PCI.CLASS.*` — `gpu` |
| **13G** | `drivers/storage.rs` | AHCI SATA, PCI NVMe (`01:08:02`) MMIO probe & live MBR/GPT inspection | `DRIVER.STORAGE.*` — `storage`, `disk` |
| **13H** | `drivers/cpu.rs` | `CPUID` vendor/brand/features, `IA32_APIC_BASE` MSR & ACPI MADT SMP cores | `cpuinfo` |
| **13I** | `drivers/usb_xhci.rs`, `mouse.rs` | PCI USB 3.x xHCI MMIO + ports, PS/2 IntelliMouse 4B wheel & sensitivity | `DRIVER.PCI.CLASS.*` — `usb`, `lspci` |

All drivers are managed through the isolated Ring 3 `.artapp` **Hardware & Device Manager** (`apps/artan_devices`, `/System/Apps/devices.artapp`, `open devices`).

## 4. Kernel-Wide Canonical Constants (`kernel/src/constants.rs`)
Every driver, core kernel subsystem, and Artan UI module shares one canonical, strictly English constant hierarchy covering VFS config paths (`PATH.CFG.*`), config keys (`DRIVER.*.KEY.*`, `SYSTEM.*.KEY.*`, `CFG_KEY.*`), serialized values/aliases (`DRIVER.*`, `SYSTEM.*`, `PANEL.*`, `LAUNCHER.*`, `THEME.*`), and PCI hardware class names (`DRIVER.PCI.CLASS.*`).
