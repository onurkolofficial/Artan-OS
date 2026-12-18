# Faz 11–13I: Yazı Tipleri, Yerelleştirme, Donanım Sürücüleri ve Merkezi Sabitler

Bu belge **Faz 11** (TrueType + UTF-8 Yazı Tipleri), **Faz 12** (Zaman Dilimi, Tarih/Saat, Klavye Düzenleri, `.artloc` `i18n`), **Faz 13A–13I** (Donanım Sürücüleri ve Donanım Yöneticisi) ve tüm çekirdek alt sistemlerini birleştiren **Merkezi Sabit Mimarisini (`kernel/src/constants.rs`)** özetler.

## 1. Faz 11 — TrueType (`.ttf`) ve Tam Türkçe UTF-8 Tipografi
- **`kernel/src/ttf.rs` & `kernel/src/font.rs`:** Harici bağımlılıksız, saf tam sayılı TrueType (`.ttf`) glif rasterleştirici (`/System/Fonts/{LiberationSans,LiberationSansBold,LiberationSerif,LiberationMono,Carlito}.ttf`) ve ASCII + tam Türkçe UTF-8 (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`) + UI sembol (`•, °, ₺, €, —, ×, ✓`) destekli `8x16` yedek motor.
- Klasik aile takma adları (`arial`, `times`, `tahoma`, `calibri`, `courier`, `consolas`) ve yerleşik `Artan Sans`/`Artan Mono`/`Artan Bold` profilleri `SYSTEM.FONT.*` sabitleriyle yönetilir (`/Data/System/font.cfg`, `font [list|set <id>]`).

## 2. Faz 12 & 14F — Zaman Dilimi, Tarih Biçimleri, Klavye ve `.artloc` Yerelleştirme
- **`kernel/src/drivers/rtc.rs`:** 7 bölgesel zaman dilimi ön ayarı, seçilebilir `DD.MM.YYYY` (`dmy`), `YYYY-MM-DD` (`ymd`) ve `MM/DD/YYYY` (`mdy`) tarih biçimleri ile `24h` / `12h` saat biçimleri (`PATH.CFG.CLOCK` = `/Data/System/clock.cfg`, `DRIVER.CLOCK.*`, `tz`, `datefmt`).
- **`kernel/src/drivers/keyboard.rs`:** 32-bit Unicode halka tamponu üzerinden canlı **Turkish Q (`trq`)**, **Turkish F (`trf`, TS 2117)** ve **US QWERTY (`us`)** düzenleri (`Alt+Shift`, `kbd <trq|trf|us>`, `PATH.CFG.INPUT` = `/Data/System/input.cfg`, `DRIVER.KEYBOARD.*`).
- **`kernel/src/i18n.rs` & `shared/src/artloc.rs`:** `/System/Languages/{en-US,tr-TR}.artloc` dil paketlerini dinamik keşfeden, `en-US` yedek dönüşü ve `{placeholder}` biçimlendirmesi sunan canlı yerelleştirme motoru (`lang [list|set <code>|next]`, `PATH.CFG.LOCALE` = `/Data/System/locale.cfg`, `SYSTEM.LOCALE.*`). Canlı dil değişimi tüm Ring 3 uygulamalara `WIN_EVENT_LANG_CHANGED` olayı ile yayınlanır.

## 3. Faz 13A–13I — Sürücüler ve Ring 3 Donanım Yöneticisi
| Faz | Modül | Donanım / Özellikler | Sabit Ad Alanı / Komutlar |
| :--- | :--- | :--- | :--- |
| **13A** | `drivers/net/{mod,e1000}.rs` | PCI Intel `e1000` DMA + Ethernet/ARP/IPv4/ICMP/UDP/DHCP/TCP + Wi-Fi profili | `DRIVER.NET.*` — `net`, `ifconfig`, `dhcp`, `ping` |
| **13B** | `drivers/audio.rs` | PCI Intel HDA MMIO / AC'97 + 8254 PIT Ch2 PC Speaker + ana mikser | `DRIVER.AUDIO.*` — `audio`, `vol` |
| **13C** | `drivers/bluetooth.rs` | PCI/USB Bluetooth HCI tarama, güç/görünürlük ve kalıcı eşleştirme | `DRIVER.BLUETOOTH.*` — `bt` |
| **13D** | `drivers/battery.rs` | ACPI EC (`0x66`) güç algılama, kalıcı güç profilleri ve **Güç Tasarrufu FX geçersiz kılması** | `DRIVER.POWER.*` — `battery`, `power` |
| **13E** | `drivers/display.rs` | UEFI GOP geometri, canlı parlaklık (`40..100%`) ve Gece Işığı filtresi | `DRIVER.DISPLAY.*` — `display` |
| **13F** | `drivers/gpu.rs` | PCI Display/GPU (`0x03`) keşfi, BAR0 VRAM ve IRQ envanteri | `DRIVER.PCI.CLASS.*` — `gpu` |
| **13G** | `drivers/storage.rs` | AHCI SATA, PCI NVMe (`01:08:02`) MMIO yoklama ve MBR/GPT inceleme | `DRIVER.STORAGE.*` — `storage`, `disk` |
| **13H** | `drivers/cpu.rs` | `CPUID` marka/özellikler, `IA32_APIC_BASE` MSR ve ACPI MADT SMP çekirdekleri | `cpuinfo` |
| **13I** | `drivers/usb_xhci.rs`, `mouse.rs` | PCI USB 3.x xHCI MMIO + portlar, PS/2 IntelliMouse 4B tekerlek ve hassasiyet | `DRIVER.PCI.CLASS.*` — `usb`, `lspci` |

Tüm bu donanımlar izole Ring 3 `.artapp` uygulaması **`apps/artan_devices`** (`/System/Apps/devices.artapp`, `open devices`) üzerinden yönetilir.

## 4. Çekirdek Geneli Merkezi Sabitler (`kernel/src/constants.rs`)
Tüm sürücülerin, çekirdek alt sistemlerinin ve UI bileşenlerinin yapılandırma yolları (`PATH.CFG.*`), anahtarları (`DRIVER.*.KEY.*`, `SYSTEM.*.KEY.*`, `CFG_KEY.*`), seçenek değerleri/takma adları (`DRIVER.*`, `SYSTEM.*`, `PANEL.*`, `LAUNCHER.*`, `THEME.*`) ve PCI sınıf isimleri (`DRIVER.PCI.CLASS.*`) tek bir İngilizce sabit ağacında birleştirilmiştir.
