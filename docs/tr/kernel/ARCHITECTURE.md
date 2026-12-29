# Artan OS — Mimari ve Klasör Yapısı

Bu belge, **Artan OS** deposunun klasör düzenini, bileşenler arası sorumluluk sınırlarını, çekirdek geneli sabit mimarisini ve bootloader–çekirdek devir (handoff) sözleşmesini açıklar.

## Klasör Yapısı

```text
Artan OS Core/
├── Cargo.toml              # Workspace tanımı (shared, boot, kernel)
├── rust-toolchain.toml     # Sabitlenen Rust sürümü ve hedef mimariler
├── boot/                   # Özel UEFI bootloader (x86_64-unknown-uefi)
│   └── src/
│       ├── main.rs         # UEFI giriş noktası, USB/kurulu/canlı medya tespiti ve boot akışı
│       ├── boot_menu.rs    # UEFI İşletim Sistemi Seçicisi ve LoadImage/StartImage zincir yükleyici
│       ├── uefi.rs         # Ham UEFI 2.x tablo, fare, cihaz yolu ve protokol tanımları
│       ├── elf.rs          # ELF64 segment ayrıştırıcı ve yükleyici
│       ├── paging.rs       # 4 seviyeli x86_64 sayfa tablosu oluşturucu
│       └── serial.rs       # Bootloader COM1 seri port loglayıcı
├── kernel/                 # 64-bit Artan OS çekirdeği (x86_64-unknown-none, sıfır çalışma zamanı .unwrap())
│   ├── linker.ld           # Higher-half bellek düzeni (0xFFFFFFFF80000000)
│   └── src/
│       ├── main.rs         # Çekirdek giriş noktası, hızlı açılış ve isteğe bağlı boot_selftest.cfg
│       ├── constants.rs    # Çekirdek geneli merkezi sabit ad alanları (BOOL, PATH, DRIVER, SYSTEM)
│       ├── serial.rs       # COM1 UART sürücüsü, 64 KiB .bss zaman damgalı dmesg halkası ve kilitsiz panik yazıcı
│       ├── crash.rs        # Ring 3 çökme koruması ve Ring 0 Panik/Kurtarma ekranı (16 GPR, RBP backtrace, AP durdurma IPI)
│       ├── recovery.rs     # Bağımsız Ring 0 Kurtarma Ortamı (fare + klavye), fsck ve tek seferlik Güvenli Kip
│       ├── security.rs     # Çok kullanıcılı hesaplar, PBKDF2-HMAC-SHA256, görev bazlı sistem yazma yetkisi ve oturumlar
│       ├── i18n.rs         # Canlı .artloc yerelleştirme motoru (/System/Languages/*.artloc)
│       ├── font.rs         # TrueType (.ttf) + ortak 8x16 Türkçe UTF-8 tipografi motoru
│       ├── ttf.rs          # Sıfırdan saf tam sayılı TrueType glif rasterleştirici
│       ├── framebuffer.rs  # GOP doğrusal framebuffer konsolu ve çizim
│       ├── shell/          # Modüler tanılama ve yönetim kabuğu (mod, fs_cmds, ui_cmds, net_cmds, hw_cmds, sys_cmds; dmesg/klog, selftest)
│       ├── arch/           # GDT, TSS, IDT (AP Halt IPI 0xFB, TLB Shootdown 0xFC), ACPI güç ve modüler syscall/ (mod, user_mem, fs, proc, ui, media, sys)
│       ├── task/           # Çok çekirdekli SMP zamanlayıcı, FPU/SSE fxsave64, süreç CR3, ELF64/.artapp yükleyici ve artand
│       ├── memory/         # Bellek yönetimi (PMM, 4-seviyeli VMM + kilitsiz sorgu, Kernel Heap, dirty-rect SHM)
│       ├── fs/             # Birleşik Artan OS Overlay VFS (günlüklü AFS, FAT12/16/32, NTFS R/O, ext4, RamFS)
│       ├── ui/             # Artan UI Birleştirici, Pencere Sunucusu, Layer-Shell Köprüsü ve Açılış Ekranları
│       │   ├── constants.rs    # UI sabit ad alanları (PANEL, LAUNCHER, THEME, APPS, CFG_KEY)
│       │   ├── compositor.rs   # Çift tamponlu birleştirici ve kırpma (scissor clip)
│       │   ├── effects.rs      # Yüzey başına bulanıklık/saydamlık, gölgeler, Güç Tasarrufu geçersiz kılması
│       │   ├── animation.rs    # 100 Hz Q16 animasyon motoru
│       │   ├── boot_splash.rs  # Saf siyah Önyükleme, Hoş Geldiniz, Güncelleme ve Kapatma/Yeniden Başlatma ekranları
│       │   ├── live_welcome.rs # Fare destekli 2 kartlı Canlı/Kurulu Değil Karşılama ekranı (Yükle / Dene) ve Seçici önizlemesi
│       │   ├── lock_screen.rs  # Tam ekran köşe-widget Kilit ve Oturum Açma ekranı
│       │   ├── shell_svc.rs    # Ring 3 artan.desktop ve artan.shell Layer-Shell konağı, --syssafemode ve bölge SHM senkronu
│       │   ├── desktop.rs      # Masaüstü orkestratörü, pencere sunucusu ve IPC olay döngüsü (eski Ring 0 açılır menüler kaldırıldı)
│       │   └── apps/           # Ring 3 paylaşımlı bellekli pencere köprüsü (remote_window.rs)
│       ├── image/          # Sıfırdan 8 formatlı saf tam sayılı görsel çözücü paketi (PNG, JPEG, GIF, WebP, BMP, ICO, TGA, PNM)
│       └── drivers/        # Donanım sürücüleri (APIC/IOAPIC/HPET, PIC, PIT, RTC, PS/2, PCI, AHCI, NVMe, .artdrv konağı, xHCI)
├── shared/                 # Ortak ABI (BootInfo v4, boot_flags), 58 syscall numarası, ortak 8x16 yazı tipi (font8x16.rs), .artapp/.artdrv/.artloc ayrıştırıcılar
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

## Boot Devir Sözleşmesi (`BootInfo` v4), İşletim Sistemi Seçici ve Canlı Karşılama

`ExitBootServices` öncesinde `artan-boot`; `\Boot\installed.flag`, `\Boot\live.flag`, `\Boot\boot.cfg` dosyalarını ve USB/çıkarılabilir medya durumunu (`EFI_DEVICE_PATH_PROTOCOL` / `EFI_BLOCK_IO_PROTOCOL`) inceler:

- **UEFI İşletim Sistemi Seçicisi (`boot/src/boot_menu.rs`) ve İşletim Sistemi Algılama Aracı (`kernel/src/os_detector.rs`):** Artan OS dahili diske kuruluysa (`\Boot\installed.flag` mevcut, Live ISO veya USB değilse) tüm UEFI ESP bölümlerini (`LocateHandleBuffer(ByProtocol, SimpleFileSystem)`) tarayarak bilinen Windows/Linux/BSD/macOS önyükleyicilerini ve 2 seviyeli `\EFI\<Vendor>\[<SubDir>\]*.efi` ikililerini PE32+ (`MZ` + `PE\0\0` + `0x020B`) doğrulamasıyla keşfeder ve `\Boot\os_entries.cfg` kayıtlarını birleştirir. En az bir harici işletim sistemi bulunursa (veya `boot_menu=always` / `F10` ile) fare (`SimplePointer` + `AbsolutePointer`), klavye, `[F5] Tara` yeniden tarama ve gerçek UEFI `LoadImage` + `StartImage` zincir yükleme destekli seçici menü açılır. Çalışma zamanında **`os-detector`** (kısayol **`os -find`**) tüm bağlı/bağlı olmayan FAT/NTFS/ext4/AFS bölümlerini derin tarar, manuel giriş yönetir ve `\Boot\os_entries.cfg` / `\Boot\boot.cfg` dosyalarını senkronize eder.
- **2 Kartlı Canlı / Kurulu Olmayan Sistem Karşılama Ekranı (`kernel/src/ui/live_welcome.rs`):** Sistem Live ISO veya USB üzerinden başlatıldıysa ya da `/Data/System/installed.cfg` yoksa çekirdek açılışta fare ve klavye destekli yan yana 2 kartlı (**"Artan OS'u Yükle"** / **"Artan OS'u Dene"**) ekranı sunar (`TR | EN` anlık dil geçişi, kurulu sistemlerde otomatik atlanır; terminalde `bootscreen live` ile önizlenebilir, `bootscreen os-selector` / `os-detector preview` ise yalnızca gerçek algılanan işletim sistemlerini `[F5] Yeniden Tara` ile gösterir).
- **Hızlı Açılış ve Bellek İçi Tanılama:** Ağır açılış self-testleri (`crypto`, `afs`, `vault`, `script`) isteğe bağlı `/Data/System/boot_selftest.cfg` arkasına alınmıştır ve terminalden `selftest` komutuyla çalıştırılabilir. Tüm çekirdek seri günlükleri 64 KiB `.bss` zaman damgalı halka tampona yazılır ve `dmesg` / `klog` ile okunur.

Bootloader (`artan-boot`), `ExitBootServices` sonrasında System V AMD64 çağrı kuralıyla (`extern "sysv64"`) çekirdeğin `kernel_main(boot_info: *const BootInfo)` fonksiyonunu çağırır:

1. `BootInfo::magic` alanı `0x4E54_5241` (`"ARTN"`) ve `BootInfo::version` alanı `4` değerini taşır.
2. `framebuffer` alanı GOP tarafından sağlanan piksel tamponunun adresini, çözünürlüğünü ve renk formatını içerir.
3. `memory_map_addr` ve `memory_map_len`, UEFI bellek haritasından sadeleştirilmiş `MemoryRegion` dizisini gösterir.
4. `rsdp_addr`, ACPI tablolarına erişim için RSDP fiziksel adresini tutar.
5. `live_disk_addr` / `live_disk_len`, optik Live ISO önyüklemesinde RAM'e alınan `ARTAN_LIVE` diskini taşır.
6. `boot_flags` (`artan_shared::boot_flags`: `LIVE_ISO`, `USB_MEDIA`, `INSTALLED_MARKER`, `BOOT_MENU_SHOWN`, `FORCE_SAFE_MODE`, `FORCE_RECOVERY`) ve `other_os_count`, UEFI önyükleme durumunu çekirdeğe aktarır.
