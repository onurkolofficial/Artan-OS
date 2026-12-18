# Artan OS — Mimari ve Klasör Yapısı

Bu belge, **Artan OS** deposunun klasör düzenini, bileşenler arası sorumluluk sınırlarını, çekirdek geneli sabit mimarisini ve bootloader–çekirdek devir (handoff) sözleşmesini açıklar.

## Klasör Yapısı

```text
Artan OS Core/
├── Cargo.toml              # Workspace tanımı (shared, boot, kernel)
├── rust-toolchain.toml     # Sabitlenen Rust sürümü ve hedef mimariler
├── boot/                   # Özel UEFI bootloader (x86_64-unknown-uefi)
│   └── src/
│       ├── main.rs         # UEFI giriş noktası ve boot akışı
│       ├── uefi.rs         # Ham UEFI 2.x tablo ve protokol tanımları
│       ├── elf.rs          # ELF64 segment ayrıştırıcı ve yükleyici
│       ├── paging.rs       # 4 seviyeli x86_64 sayfa tablosu oluşturucu
│       └── serial.rs       # Bootloader COM1 seri port loglayıcı
├── kernel/                 # 64-bit Artan OS çekirdeği (x86_64-unknown-none)
│   ├── linker.ld           # Higher-half bellek düzeni (0xFFFFFFFF80000000)
│   └── src/
│       ├── main.rs         # Çekirdek giriş noktası ve önyükleme hattı
│       ├── constants.rs    # Çekirdek geneli merkezi sabit ad alanları (BOOL, PATH, DRIVER, SYSTEM)
│       ├── crash.rs        # Çökme koruması, Ring 0 Panik/Kurtarma ekranı ve çökme günlükleri
│       ├── recovery.rs     # Bağımsız Ring 0 Kurtarma Ortamı, fsck ve Güvenli Kip
│       ├── security.rs     # Çok kullanıcılı hesaplar, yetki yükseltme ve oturum yaşam döngüsü
│       ├── i18n.rs         # Canlı .artloc yerelleştirme motoru (/System/Languages/*.artloc)
│       ├── font.rs         # TrueType (.ttf) + 8x16 Türkçe UTF-8 tipografi motoru
│       ├── ttf.rs          # Sıfırdan saf tam sayılı TrueType glif rasterleştirici
│       ├── framebuffer.rs  # GOP doğrusal framebuffer konsolu ve çizim
│       ├── shell.rs        # Sistem tanılama ve yönetim kabuğu
│       ├── arch/           # GDT, TSS, IDT, SYSCALL/SYSRETQ ve ACPI güç yönetimi (power.rs)
│       ├── task/           # Zamanlayıcı, süreç CR3, ELF64/.artapp yükleyici ve autostart
│       ├── memory/         # Bellek yönetimi (PMM, 4-seviyeli VMM, 96 MiB Kernel Heap, SHM)
│       ├── fs/             # Birleşik Artan OS Overlay VFS (yazılabilir FAT16/32 + RamFS)
│       ├── ui/             # Artan UI Masaüstü, Pencere Sunucusu, Efekt Motoru ve Görsel Çözücüler
│       │   ├── constants.rs    # UI sabit ad alanları (PANEL, LAUNCHER, THEME, APPS, CFG_KEY)
│       │   ├── compositor.rs   # Çift tamponlu birleştirici ve kırpma (scissor clip)
│       │   ├── effects.rs      # Yüzey başına bulanıklık/saydamlık, gölgeler, Güç Tasarrufu geçersiz kılması
│       │   ├── animation.rs    # 100 Hz Q16 animasyon motoru
│       │   ├── boot_splash.rs  # Saf siyah Önyükleme, Hoş Geldiniz, Güncelleme ve Kapatma/Yeniden Başlatma ekranları
│       │   ├── lock_screen.rs  # Tam ekran köşe-widget Kilit ve Oturum Açma ekranı
│       │   ├── start_menu.rs   # 2 kipli (Panel / Tam Ekran) Başlatıcı (Izgara/Liste, A-Z/Düz, S/M/L)
│       │   ├── panel.rs        # 3 konumlu yüzen/sabit paneller ve sürükle-bırak sıralamalı Dockbar
│       │   ├── desktop.rs      # Masaüstü orkestratörü, pencere sunucusu ve IPC olay döngüsü
│       │   ├── kit/            # Artan UI bileşen kütüphanesi (Layout, Card, Button, TextBox, Slider...)
│       │   ├── apps/           # Ring 3 paylaşımlı bellekli pencere köprüsü (remote_window.rs)
│       │   └── image/          # Sıfırdan 8 formatlı saf tam sayılı görsel çözücü paketi
│       │       ├── mod.rs      # Birleşik ImageBuffer, AnimatedImage ve Catmull-Rom ölçekleyici
│       │       ├── png.rs      # PNG (RFC 1950 Zlib / RFC 1951 DEFLATE)
│       │       ├── jpeg.rs     # Baseline (SOF0) & Progressive (SOF2) JPEG
│       │       ├── gif.rs      # GIF87a/89a LZW + çok kareli animasyon
│       │       ├── bmp.rs      # BMP / DIB (1..32-bpp, RLE8/RLE4, Bitfields)
│       │       ├── ico.rs      # Windows ICO / CUR (gömülü PNG veya DIB + AND maskesi)
│       │       ├── tga.rs      # Truevision TGA (ham & RLE)
│       │       ├── pnm.rs      # Netpbm P1–P6 (PBM / PGM / PPM)
│       │       └── webp/       # WebP (VP8L RFC 9649 + VP8 RFC 6386 + VP8X/ALPH/ANMF)
│       └── drivers/        # Donanım sürücüleri (PIC, PIT, RTC, PS/2, PCI, AHCI, NVMe, e1000, HDA, BT, ACPI, GPU, CPU, xHCI)
├── shared/                 # Bootloader, çekirdek ve Ring 3 SDK ortak ABI, .artapp ve .artloc tanımları
├── sdk/                    # Bağımsız Ring 3 uygulama geliştirme kütüphaneleri (libartan, libartan-ui)
├── apps/                   # Bağımsız Ring 3 .artapp uygulamaları (calculator, settings, filemanager, terminal, monitor, devices, uikit, installer, cli)
├── tools/artapp-pack/      # Komut satırı .artapp paketleme aracı
├── assets/                 # Simgeler (Icons/), yazı tipleri (Fonts/), dil paketleri (Languages/*.artloc), görseller ve duvar kağıtları
├── scripts/                # Windows derleme, FAT16 disk imajı, .artapp paketleme ve QEMU betikleri
└── docs/                   # Türkçe (tr/), İngilizce (en/) ve Geliştirici (dev/) dokümantasyonu
```

## Kalıcı Disk ve VFS Klasör Hiyerarşisi (`/`)

```text
/
├── Boot/                     # UEFI kernel.elf ve boot.cfg
├── Artan/
│   ├── Apps/                 # Kullanıcı tarafından yüklenen .artapp uygulamaları
│   └── Users/                # Kullanıcı ev dizinleri (/Artan/Users/<user>/{Desktop,Documents,Downloads,Pictures})
├── Data/
│   ├── Apps/{app.id}/        # Sistem ve kullanıcı uygulamalarının kalıcı verileri (settings.cfg, *.state, ...)
│   ├── Logs/{app.id}/log.txt # Uygulama bazlı zaman damgalı günlük dosyaları
│   ├── Logs/System/crash*    # Çekirdek & sistem çökme raporları ve last_update.log
│   ├── System/               # İşletim sistemi yapılandırmaları (users.cfg, session.cfg, clock.cfg, ...)
│   └── Temp/                 # Geçici RAM tabanlı çalışma alanı
└── System/                   # Salt okunur sistem uygulamaları, sürücüler, yazı tipleri, .artloc dil paketleri ve arayüz varlıkları
```

## Merkezi Çekirdek Sabit Mimarisi (`kernel/src/constants.rs`)

Çekirdek genelinde dağınık metin sabitlerini ve yerelleştirilmiş takma adları ortadan kaldırmak için tüm yapılandırma yolları, anahtarlar, seçenek değerleri, donanım/PCI tanımlayıcıları ve komut takma adları hiyerarşik, sıfır çalışma zamanı maliyetli `const` ad alanlarında toplanmıştır:

- **`kernel/src/constants.rs`:**
  - `BOOL`: Standart boolean sabitleri (`TRUE`, `FALSE`, `ON`, `OFF`) ve ortak `matches_any` / `parse_bool_flag` yardımcıları.
  - `PATH`: Tüm VFS yapılandırma dosyaları (`PATH.CFG.*`), sistem dizinleri (`PATH.DIR.*`) ve yerleşik `.artapp` paket yolları (`PATH.APP.*`).
  - `DRIVER`: Tüm sürücü yapılandırma anahtarları, değerleri ve İngilizce donanım tanımlayıcıları (`DRIVER.POWER.*`, `DRIVER.KEYBOARD.*`, `DRIVER.CLOCK.*`, `DRIVER.AUDIO.*`, `DRIVER.DISPLAY.*`, `DRIVER.BLUETOOTH.*`, `DRIVER.NET.*`, `DRIVER.STORAGE.*`, `DRIVER.PCI.CLASS.*`).
  - `SYSTEM`: Çekirdek alt sistem sabitleri (`SYSTEM.BOOT.*`, `SYSTEM.SECURITY.*`, `SYSTEM.LOCALE.*`, `SYSTEM.FONT.*`, `SYSTEM.AUTOSTART.*`, `SYSTEM.UPDATE.*`, `SYSTEM.IMAGE.*`).
- **`kernel/src/ui/constants.rs` (`constants::ui`):**
  - `PANEL` (`SIZE`, `ALIGN`, `DOCK`, `LAYOUT`), `LAUNCHER` (`MODE`, `VIEW`, `SORT`, `ICON_SIZE`), `THEME` (`MODE`, `NAME`, `WALLPAPER`), `APPS` (`ID`, `ALIAS`, `CATEGORY`) ve `CFG_KEY`.
- Tüm çekirdek kodları, yapılandırma dosyaları ve seri günlükler %100 İngilizce tutulur; son kullanıcı dil metinleri yalnızca `/System/Languages/*.artloc` kataloglarında yaşar.

## Bileşen Sorumlulukları

| Bileşen | Hedef (Target) | Sorumluluk |
| :--- | :--- | :--- |
| `artan-shared` | Ortak (`#![no_std]`) | `BootInfo`, sistem çağrısı numaraları, `.artapp` konteyner ve `.artloc` dil paketi sözleşmelerini tanımlar. |
| `artan-boot` | `x86_64-unknown-uefi` | UEFI ortamında çalışır; donanım bilgisini toplar, `kernel.elf` dosyasını yükler, sayfalama kurar ve çekirdeğe geçer. |
| `artan-kernel` | `x86_64-unknown-none` | `0xFFFFFFFF80000000` adresinde çalışan asıl 64-bit çekirdek, sürücüler ve Artan UI pencere sunucusudur. |
| `sdk/` + `apps/` | `x86_64-unknown-none` | İzole `Ring 3` (`0x400000`) sanal adres alanında çalışan bağımsız `.artapp` masaüstü ve CLI uygulamalarıdır. |

## Boot Devir Sözleşmesi (Handoff Contract)

Bootloader (`artan-boot`), `ExitBootServices` sonrasında System V AMD64 çağrı kuralıyla (`extern "sysv64"`) çekirdeğin `kernel_main(boot_info: *const BootInfo)` fonksiyonunu çağırır:

1. `BootInfo::magic` alanı `0x4E54_5241` (`"ARTN"`) değerini taşır.
2. `framebuffer` alanı GOP tarafından sağlanan piksel tamponunun adresini, çözünürlüğünü ve renk formatını içerir.
3. `memory_map_addr` ve `memory_map_len`, UEFI bellek haritasından sadeleştirilmiş `MemoryRegion` dizisini gösterir.
4. `rsdp_addr`, ACPI tablolarına erişim için RSDP fiziksel adresini tutar.
