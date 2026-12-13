# Faz 11–13I: Yazı Tipleri, Yerelleştirme ve Donanım Sürücüleri

Bu belge **Faz 11** (Yazı Tipleri & Türkçe UTF-8), **Faz 12** (Zaman Dilimi, Tarih/Saat, Klavye Düzenleri, `i18n`) ve **Faz 13A–13I** (Donanım Sürücüleri ve Donanım Yöneticisi) mimarisini özetler.

## 1. Faz 11 — Yazı Tipi Alt Sistemi ve Tam Türkçe UTF-8 Tipografi
- **`kernel/src/font.rs`:** ASCII + tam Türkçe UTF-8 (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`) + semboller (`•, °, ₺, €, —, ×, ✓`) için yüksek netlikte `8x16` glifler ve `Compositor::draw_text_scaled` (`2x`–`4x` ölçek).
- `/System/Fonts/*.afnt` üzerinden seçilebilir `Artan Sans`, `Artan Mono` ve `Artan Bold` profilleri (`/Data/System/font.cfg`, `font [list|set <sans|mono|bold>]`).
- `TextBox` ve `TerminalApp` tam UTF-8 karakter sınırı güvenliği ile Türkçe giriş destekler.

## 2. Faz 12 — Zaman Dilimi, Tarih Biçimleri, Klavye ve `i18n`
- **`kernel/src/drivers/rtc.rs`:** 7 bölgesel zaman dilimi ön ayarı, `GG.AA.YYYY` / `YYYY-AA-GG` / `AA/GG/YYYY` tarih ve `24s` / `12s` saat biçimleri (`/Data/System/clock.cfg`, `tz`, `datefmt`).
- **`kernel/src/drivers/keyboard.rs`:** 32-bit Unicode halka tamponu üzerinden canlı **Türkçe Q (`trq`)**, **Türkçe F (`trf`, TS 2117)** ve **US QWERTY (`us`)** çözücüleri (`Alt+Shift`, `kbd <trq|trf|us>`, `/Data/System/input.cfg`).
- **`kernel/src/i18n.rs`:** `/System/Languages/tr-TR.txt` ve `en-US.txt` tabanlı canlı dil motoru (`lang <tr|en>`, `/Data/System/locale.cfg`) ve `SettingsApp` içindeki 4. **`Bölge & Dil`** sekmesi.

## 3. Faz 13A–13I — Sürücüler ve Donanım Yöneticisi
| Faz | Modül | Donanım / Özellikler | Kabuk Komutları |
| :--- | :--- | :--- | :--- |
| **13A** | `drivers/net/{mod,e1000}.rs` | PCI Intel `e1000` DMA + Ethernet/ARP/IPv4/ICMP/UDP/DHCP/TCP + Wi-Fi profili | `net`, `ifconfig`, `dhcp`, `ping` |
| **13B** | `drivers/audio.rs` | PCI Intel HDA MMIO / AC'97 + 8254 PIT Ch2 PC Speaker + ana mikser | `audio`, `vol` |
| **13C** | `drivers/bluetooth.rs` | PCI/USB Bluetooth HCI tarama, güç/görünürlük ve kalıcı eşleştirme | `bt` |
| **13D** | `drivers/battery.rs` | ACPI EC (`0x66`) güç kaynağı algılama ve kalıcı güç profilleri | `battery`, `power` |
| **13E** | `drivers/display.rs` | UEFI GOP geometri, canlı parlaklık (`40..100%`) ve Gece Işığı filtresi | `display` |
| **13F** | `drivers/gpu.rs` | PCI Display/GPU (`0x03`) keşfi, BAR0 VRAM ve IRQ envanteri | `gpu` |
| **13G** | `drivers/storage.rs` | AHCI SATA, PCI NVMe (`01:08:02`) MMIO yoklama ve MBR/GPT inceleme | `storage`, `disk` |
| **13H** | `drivers/cpu.rs` | `CPUID` marka/özellikler, `IA32_APIC_BASE` MSR ve ACPI MADT SMP çekirdekleri | `cpuinfo` |
| **13I** | `drivers/usb_xhci.rs`, `mouse.rs` | PCI USB 3.x xHCI MMIO + portlar, PS/2 IntelliMouse 4B tekerlek ve hassasiyet | `usb`, `lspci` |

Tüm bu sürücüler **`kernel/src/ui/apps/devices.rs`** (`open devices` / Başlat Menüsü -> **Donanım Yöneticisi**) uygulaması üzerinden tek ekrandan izlenip yönetilebilir.
