# Phases 11–13I: Fonts, Localization & Hardware Drivers

This document covers **Phase 11** (Font Subsystem & Turkish UTF-8), **Phase 12** (Timezones, Date Formats, Keyboard Layouts & Live `i18n`), and **Phases 13A–13I** (Hardware Drivers & Device Manager).

## 1. Phase 11 — Font Subsystem & Full Turkish UTF-8 Typography
- **`kernel/src/font.rs`:** Native `8x16` high-definition diacritic glyphs for all Turkish letters (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`) and UI/currency symbols (`•, °, ₺, €, —, ×, ✓`), plus `Compositor::draw_text_scaled` (`2x`–`4x`).
- Selectable `Artan Sans`, `Artan Mono`, and `Artan Bold` profiles (`/System/Fonts/*.afnt`, `/Data/System/font.cfg`, `font [list|set <sans|mono|bold>]`).
- Full UTF-8 char-boundary safety inside `TextBox` and `TerminalApp`.

## 2. Phase 12 — Timezones, Date Formats, Keyboard Layouts & `i18n`
- **`kernel/src/drivers/rtc.rs`:** 7 regional timezone presets, selectable `DD.MM.YYYY` / `YYYY-MM-DD` / `MM/DD/YYYY` date and `24h` / `12h` time formats (`/Data/System/clock.cfg`, `tz`, `datefmt`).
- **`kernel/src/drivers/keyboard.rs`:** 32-bit Unicode ring buffer supporting live **Turkish Q (`trq`)**, **Turkish F (`trf`, TS 2117)**, and **US QWERTY (`us`)** layouts (`Alt+Shift`, `kbd <trq|trf|us>`, `/Data/System/input.cfg`).
- **`kernel/src/i18n.rs`:** Live bilingual catalog loader (`/System/Languages/tr-TR.txt` & `en-US.txt`, `lang <tr|en>`, `/Data/System/locale.cfg`) exposed in the 4th **Region & Language** Settings tab.

## 3. Phases 13A–13I — Hardware Drivers & Device Manager
| Phase | Module | Hardware / Capabilities | Shell Commands |
| :--- | :--- | :--- | :--- |
| **13A** | `drivers/net/{mod,e1000}.rs` | PCI Intel `e1000` DMA + Ethernet/ARP/IPv4/ICMP/UDP/DHCP/TCP + Wi-Fi profile | `net`, `ifconfig`, `dhcp`, `ping` |
| **13B** | `drivers/audio.rs` | PCI Intel HDA MMIO / AC'97 + 8254 PIT Ch2 PC Speaker + master mixer | `audio`, `vol` |
| **13C** | `drivers/bluetooth.rs` | PCI/USB Bluetooth HCI probe, power/discoverable & paired device store | `bt` |
| **13D** | `drivers/battery.rs` | ACPI EC (`0x66`) power source probe & persistent power profiles | `battery`, `power` |
| **13E** | `drivers/display.rs` | UEFI GOP geometry, live brightness (`40..100%`) & Night Light filter | `display` |
| **13F** | `drivers/gpu.rs` | PCI Display/GPU (`0x03`) enumeration, BAR0 VRAM & IRQ inventory | `gpu` |
| **13G** | `drivers/storage.rs` | AHCI SATA, PCI NVMe (`01:08:02`) MMIO probe & live MBR/GPT inspection | `storage`, `disk` |
| **13H** | `drivers/cpu.rs` | `CPUID` vendor/brand/features, `IA32_APIC_BASE` MSR & ACPI MADT SMP cores | `cpuinfo` |
| **13I** | `drivers/usb_xhci.rs`, `mouse.rs` | PCI USB 3.x xHCI MMIO + ports, PS/2 IntelliMouse 4B wheel & sensitivity | `usb`, `lspci` |

All drivers are surfaced in the unified 4-tab **Hardware & Device Manager** desktop app (`kernel/src/ui/apps/devices.rs`, `open devices`).
