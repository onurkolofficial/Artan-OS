# Artan OS — Geliştirme Yol Haritası

Bu belge, **Artan OS** projesinin sıfırdan, yavaş ve planlı şekilde nasıl geliştirileceğini özetler. Her faz sonunda çalışan ve doğrulanabilir bir çıktı elde etmek hedeflenir.

## Temel İlkeler

- **Sıfırdan Çekirdek ve Bootloader:** Linux tabanlı değil; kendi UEFI bootloader'ımız (`artan-boot`) ve kendi 64-bit çekirdeğimiz (`artan-kernel`) ile ilerlenir.
- **Harici OS Crate'i Yok:** Bootloader dahil hiçbir aşamada üçüncü parti UEFI/OS kütüphanelerine bağımlılık eklenmez; UEFI protokolleri ve donanım sürücüleri kendimiz tarafından yazılır.
- **Dil ve Mimari:** Rust (`#![no_std]`) + satır içi `x86_64` Assembly.
- **Geliştirme Ortamı:** Doğrudan Windows üzerinde `rustup` + `QEMU` (OVMF UEFI).

---

## Fazlar

### Faz 0 — Temel İskelet ve Araç Zinciri (Tamamlandı)
- Windows'ta Rust (`x86_64-unknown-uefi`, `x86_64-unknown-none`) ve QEMU ortamının kurulması.
- Basit ve ayırt edilebilir klasör yapısının oluşturulması (`boot/`, `kernel/`, `shared/`, `scripts/`, `docs/`).
- `BootInfo` veri sözleşmesinin taslağının hazırlanması.
- Her iki hedefin (`artan-boot`, `artan-kernel`) derlendiğinin doğrulanması.

### Faz 1 — Bootloader'dan Çekirdeğe Geçiş (Tamamlandı)
- `artan-boot` içinde ham UEFI `SystemTable`, `BootServices`, `GOP` (ekran) ve `SimpleFileSystem` protokollerinin yazılması.
- `kernel.elf` dosyasının ESP diskinden okunması ve ELF64 yükleyicisi ile belleğe yerleştirilmesi.
- Higher-half sayfa tablolarının (`PML4`) kurulması, `ExitBootServices` çağrısı ve `kernel_main(&BootInfo)` noktasına atlama.
- `artan-kernel` içinde COM1 seri port loglama ve framebuffer üzerine ilk metin/durum ekranının çizilmesi.

### Faz 2 — CPU Tabloları, Kesmeler ve Girdi (Tamamlandı)
- GDT (Global Descriptor Table) ve TSS (`IST1` Double Fault yığını ile) kurulumu.
- IDT (Interrupt Descriptor Table), Assembly ISR giriş noktaları ve CPU istisna yakalayıcıları (`#BP` öz-testi dahil).
- Çift 8259A PIC yeniden eşlemesi (`32..47`), `100 Hz` 8254 PIT zamanlayıcısı ve 8042 PS/2 klavye sürücüsü + canlı konsol.

### Faz 3 — Bellek Yönetimi (Tamamlandı)
- UEFI bellek haritasından beslenen Fiziksel Bellek Yöneticisi (PMM — bitmap çerçeve ayırıcı).
- Sanal Bellek Yöneticisi (VMM — 4 seviyeli `x86_64` sayfalama ve alt yarı temizliği).
- Çekirdek içi birleştirici dinamik bellek ayırıcı (`alloc` desteği için kernel heap) ve etkileşimli bellek komutları (`mem`, `heaptest`).

### Faz 4 — Çoklu Görev ve Kullanıcı Alanı (Tamamlandı)
- Çekirdek görevleri (kernel threads), kesme tabanlı bağlam değiştirme (preemptive context switch) ve Round-Robin zamanlayıcı (scheduler).
- `Ring 3` kullanıcı moduna geçiş, `syscall`/`sysretq` arayüzü ve kullanıcı modu yetki ihlali (`#GP`/`#PF`) yalıtımı.

### Faz 5A — Depolama, AHCI SATA, FAT ve VFS (Tamamlandı)
- PCI veri yolu tarayıcısı ve AHCI 1.3 SATA DMA blok cihaz sürücüsü (`IDENTIFY` + `READ DMA`).
- MBR/GPT/VBR algılamalı FAT12/16/32 okuyucu (`/disk`) ve yazılabilir bellek içi RamFS (`/ram`) üzerinde birleşik VFS katmanı.
- `ls`, `cat`, `write`, `mkdir`, `rm`, `disk` kabuk komutları ve `SYS_READ_FILE` / `SYS_WRITE_FILE` sistem çağrıları.

### Faz 5B — Yerel Klasör Hiyerarşisi, `user/` SDK ve ELF64 Yükleyici (Tamamlandı)
- Artan OS özgün kök dizin hiyerarşisi (`/Boot`, `/Artan/*`, `/Data/*`, `/System/*`) üzerinde birleşik Overlay VFS.
- Süreç başına izole `CR3` sanal adres alanı ve `Ring 3` ELF64 program yükleyici (`elf_loader.rs`).
- `user/` altında `libartan` kütüphanesi ve derlenen gerçek `Ring 3` uygulamaları (`hello.elf`, `sysinfo.elf`, `listdir.elf`).

### Faz 5C — Artan UI Grafik Masaüstü ve PS/2 Fare (Tamamlandı)
- 8042 PS/2 yardımcı fare sürücüsü (`IRQ12`) ve çift tamponlu (*double-buffered*) Artan UI birleştirici (`Compositor`).
- `/System/ui/Themes/artan-ui.cfg` temalı Artan UI Pencere Yöneticisi: taşınabilir **Artan Terminal**, tıklanabilir **Dosya Yöneticisi (`filemanager`)** ve canlı **Sistem İzleyici** pencereleri.

### Faz 6 — Kalıcı Disk Yazma ve Sistem Görsel Varlıkları (Tamamlandı)
- AHCI SATA `WRITE DMA EXT` (`0x35`) / `WRITE DMA` (`0xCA`) ve `FLUSH CACHE` (`0xEA` / `0xE7`) donanım yazma desteği.
- İkiz FAT tablo güncellemeli, VFAT `LFN` destekli yazılabilir `FAT16`/`FAT32` sürücüsü (`write_file`, `create_dir`, `remove`).
- Standart `64 MiB` MBR + FAT16 kalıcı disk imajı (`build/artan-disk.img`), `SYS_MKDIR` / `SYS_REMOVE` / `SYS_SYNC` çağrıları, Ring 3 `/Artan/Apps/note.elf` uygulaması ve `assets/` -> `/System/ui/{Images,Wallpapers}` varlık düzeni.

### Faz 7A — Birleşik Görsel Çözücü Paketi ve Artan UI Efekt Motoru (Tamamlandı)
- Sıfırdan saf tam sayılı `#![no_std]` **8 formatlı görsel çözücü paketi (`kernel/src/image/`)**: **PNG** (Zlib/DEFLATE), **JPEG** (Baseline `SOF0` + Progressive `SOF2`), **GIF** (`GIF87a/89a` LZW + çok kareli `AnimatedImage`), **WebP** (kayıpsız `VP8L` RFC 9649 + kayıplı `VP8 ` RFC 6386 + `VP8X`/`ALPH`/`ANMF`), **BMP** (`CORE`–`V5`, `RLE8`/`RLE4`/`BITFIELDS`), **ICO/CUR**, **TGA** (ham/RLE) ve **PNM (`P1`–`P6`)** ile pürüzsüz alan-ortalamalı (`scale_smooth`) ve bikübik (`scale_cover`) ölçekleme.
- **Yüzey Bazlı Artan UI Efekt Motoru (`effects.rs`):** Paneller, Uygulama Pencereleri ve Başlatıcı için ayrı bulanıklık (`0..16 px`) ve saydamlık (`96..255`) profilleri, O(1) kayan pencereli buzlu cam bulanıklığı, çok katmanlı yumuşak gölgeler, **Güç Tasarrufu kipi otomatik görsel efekt geçersiz kılması** ve `imginfo` / `fx` komutları.

### Faz 7B — Gerçek Zaman Saati (CMOS / RTC) ve Masaüstü Mimarisi (Tamamlandı)
- `x86_64` CMOS/RTC sürücüsü ile donanımdan gerçek tarih ve saat okuma (BCD/İkili dönüşüm, yüzyıl ve saat dilimi desteği).
- Üst/alt panelde canlı saat/tarih gösterimi ve kalıcı FAT dosya kayıtlarına gerçek oluşturulma/değiştirilme zaman damgası yazılması.
- **Modüler Artan UI Masaüstü Mimarisi:** 3 seçenekli kalıcı panel düzeni (`Sadece Üst`, `Sadece Alt`, `Üst ve Alt`), 3 başlıklı kontrol (`—`, `□`, `×`) + 8 yönlü kenar-köşe yeniden boyutlandırılabilir dinamik `WindowManager` ve resmi `onCreate -> onStart -> onResume <-> onPause -> onSaveState -> onClose` uygulama yaşam döngüsü (`DesktopApp`).

### Faz 7C — Artan Başlat Menüsü, Duvar Kağıdı Yöneticisi ve Aydınlık/Koyu Tema (Tamamlandı)
- Aktif panel düzenine duyarlı buzlu cam **Artan Başlat Menüsü** (`logo.png` başlığı, uygulama başlatıcılar, hızlı tema değiştirici ve donanımsal **Yeniden Başlat / Sistemi Kapat** ACPI güç kontrolü).
- Sistem genelinde anlık **Aydınlık Tema (`Artan UI Light`)** ve **Koyu Tema (`Artan UI Dark`)** desteği.
- `/System/ui/Wallpapers/wallpaper_01..09.jpg` görsellerini canlı küçük resim önizlemesiyle masaüstüne uygulayan ve tema/panel/duvar kağıdı seçimlerini `/Data/System/desktop.cfg` + `/System/ui/Themes/artan-ui.cfg` içine kalıcı olarak kaydeden **Görünüm ve Duvar Kağıdı** uygulaması.

### Faz 7D — Sistem Animasyon Motoru ve Bikübik Duvar Kağıdı Kalitesi (Tamamlandı)
- `100 Hz` donanım zamanlayıcısına kenetli `Q16` sabit noktalı *tweening* ve 6 *easing* eğrisi (`Linear`, `SmoothStep`, `CubicOut`, `CubicIn`, `QuartOut`, `SpringOut`) ile `anim` kontrol komutu.
- Pencere açılış yaylanması, kapanış erimesi, görev çubuğu düğmesine süzülerek küçülme/geri dönme, tam ekran/panel kaymaları, odak renk geçişleri ve Başlat Menüsü kayma/belirme animasyonları.
- Ortonormal JPEG `IDCT` düzeltmesi, JFIF `4:2:0` doğrusal renk ara değerlemesi ve 2-aşamalı ayrılabilir **Catmull-Rom Bikübik** (`load_from_vfs_cover`) duvar kağıdı örnekleyicisi.

### Faz 7E — Artan UI Sistem Bileşen Kütüphanesi, Önizlemeler ve Yüzen Paneller (Tamamlandı)
- Tekrar kullanılabilir yerel **Artan UI** bileşen kütüphanesi (`kernel/src/ui/kit/`), istemci fare yakalama/hover ve genişletilmiş PS/2 klavye gezinme desteği: `Layout` (`Vertical` / `Horizontal`), `Card`, `Label`, `Divider`, `Button`, `TextBox`, `CheckBox`, `ToggleSwitch`, `SelectBox`, `Slider`, `ProgressBar`, `TabBar` ve `ListView`.
- 3 sekmeli canlı efekt/animasyon kaydırıcılı **Görünüm ve Duvar Kağıdı** (`SettingsApp`) entegrasyonu ve etkileşimli **Artan UI Bileşen Vitrini** (`open uikit`) uygulaması.
- `Compositor::capture_thumbnail` engelsiz pencere küçük resmi, `250 ms` beklemeli **Dockbar Önizleme Kartı (`dock_preview.rs`)**, MRU canlı önizlemeli **`Alt+Tab` Pencere Değiştirici (`task_switcher.rs`)** ve açılıp kapatılabilen kenar boşluklu **Yüzen Panel (`panel_floating`)** desteği.

---

### Faz 7F — Artan UI Tema Uyumlu Simge Paketi (Tamamlandı)
- **Aydınlık** ve **Koyu** `ArtanTheme` paletlerine otomatik uyum sağlayan, 31 sistem simgesini içeren yerel **Artan UI Simge Paketi** (`kernel/src/ui/icons.rs`, `/System/ui/Icons/artan-pack.cfg`).
- VFS'ten PNG/JPEG dosya önbellekleme (`AppIcon::Image`) veya tema uyumlu vektörel/piksel simge (`AppIcon::Pack`) desteği.

### Faz 8 — Artan Uygulama Simgesi Sistemi (Tamamlandı)
- Tüm `DesktopApp` uygulamaları için `app_icon() -> AppIcon` sözleşmesi (PNG/JPEG görsel veya Artan UI Simge Paketi).
- Uygulama penceresi başlık çubuğunun **en solunda (`18x18`)**, Başlat Menüsü'nde, `Alt+Tab` kartlarında, Dockbar düğmelerinde ve önizleme kartlarında uygulama simgesinin gösterilmesi.

### Faz 8A — Dockbar Görünüm Kipleri (Tamamlandı)
- Panel/dockbar üzerinde seçilebilir ve kalıcı iki görünüm kipi (`DockDisplayMode`): **Sadece Simge** (`IconOnly`) ve **Simge ve Başlık** (`IconAndTitle`).
- `SettingsApp` ve `panel dock <icon|title>` kabuk komutu ile anlık geçiş ve `/Data/System/desktop.cfg` kalıcılığı.

### Faz 8B — Masaüstü Kısayolları, Marquee Seçim Alanı ve Sağ Tık Menüsü (Tamamlandı)
- `DesktopSurface` (`86x90` hücre ızgarası) üzerinde sürükle-bırak **masaüstü kısayolları** ve `/Data/Artan/desktop_icons.cfg` kalıcılığı.
- Boş masaüstünde fare sürükleyerek çoklu **Marquee seçim dikdörtgeni**, çift tık / `Enter` ile açma, `Delete` ile kaldırma ve buzlu cam **sağ tık bağlam menüsü (`context_menu.rs`)**.

### Faz 9 — Artan UI Diyalog Pencereleri (Tamamlandı)
- Uygulamaların ortak kullanabileceği modal ve tema uyumlu Artan UI diyalog sistemi (`kernel/src/ui/dialog.rs`): `MessageBox` (`Info`/`Warn`/`Error`/`Success`), `ConfirmDialog`, `InputDialog` ve VFS gezintili `FileDialog` (Aç / Farklı Kaydet) + `dialog` kabuk komutu.

### Faz 10 — Artan Kullanıcı Sistemi ve Yönetici Yetki Sistemi (Tamamlandı)
- Çoklu kullanıcı hesapları (`/Artan/Users/<kullanici>`), tuzlu özyinelemeli parola karması (`/Data/System/users.cfg`), varsayılan `artan` (Yönetici) ve `misafir` (Standart) hesapları (`kernel/src/security.rs`).
- Grafik **Kilit / Kullanıcı Değiştirme Ekranı (`lock_screen.rs`)**, Başlat Menüsü ve sağ tık kilit entegrasyonu, yönetici yetkisi (`sudo`/`su`/`useradd`/`passwd`) ve `/Data/System` + `/System/ui/Themes` yazma koruması.

### Faz 11 — Yazı Tiplerinin Eklenmesi ve Türkçe UTF-8 Tipografi (Tamamlandı)
- Eksiksiz **Türkçe UTF-8 (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`)** ve UI sembol (`•, °, ₺, €, —, ×, ✓`) destekli yüksek çözünürlüklü `8x16` + ölçeklenebilir (`2x`–`4x`) yazı tipi motoru (`kernel/src/font.rs`, `/System/Fonts/*.afnt`).
- Seçilebilir `Artan Sans`, `Artan Mono` ve `Artan Bold` profilleri, tam UTF-8 karakter-sınır güvenli `TextBox` düzenleme ve `font` komutu.

### Faz 12 — Zaman Dilimleri, Tarih Formatları, Klavye Girişleri ve Yerelleştirme (Tamamlandı)
- Bölgesel zaman dilimi kataloğu (`İstanbul UTC+03`, `UTC`, `Berlin`, `Bakü`, `New York`, `Tokyo`), özelleştirilebilir **tarih (`GG.AA.YYYY`, `YYYY-AA-GG`, `AA/GG/YYYY`)** ve **saat (`24s`/`12s`)** biçimleri (`/Data/System/clock.cfg`).
- Canlı **Türkçe Q**, **Türkçe F (TS 2117)** ve **US QWERTY** klavye düzenleri (`Alt+Shift` veya `kbd <trq|trf|us>`), `/System/Languages/{tr-TR,en-US}.txt` tabanlı canlı `i18n` motoru ve 4. **`Bölge & Dil`** ayar sekmesi.

### Faz 13 — Sürücüler ve Donanımların Uyumlu Hale Getirilmesi (Tamamlandı)
- **Faz 13A — Ağ Sürücüsü ve TCP/IP Yığını (`drivers/net/`):** PCI **Intel `e1000`** Bus-Master DMA sürücüsü, Ethernet II, ARP, IPv4, ICMP Echo (`ping`), UDP, **DHCP istemcisi**, TCP SYN tarama ve Wi-Fi profil yönetimi (`net`, `dhcp`, `ping`).
- **Faz 13B — Ses Sürücüsü (`drivers/audio.rs`):** PCI **Intel HD Audio (HDA)** MMIO / **AC'97** algılama, 8254 PIT Kanal 2 donanım PC Speaker sentezleyici ve kalıcı ana ses/sessiz mikseri (`audio`, `vol`).
- **Faz 13C — Bluetooth Sürücüsü (`drivers/bluetooth.rs`):** PCI/USB Bluetooth HCI keşfi, güç/görünürlük durum makinesi ve kalıcı eşleşmiş aygıt kaydı (`bt`).
- **Faz 13D — Batarya ve Güç Yönetimi (`drivers/battery.rs`):** ACPI EC (`0x66`) güç kaynağı algılama ve kalıcı güç profilleri (`Yüksek Performans`, `Dengeli`, `Güç Tasarrufu` — `battery`, `power`).
- **Faz 13E — Monitör / Ekran Sürücüsü (`drivers/display.rs`):** UEFI GOP panel geometrisi, canlı **ekran parlaklığı (`40..100%`)** ve **Gece Işığı** sıcak renk filtresi (`display`).
- **Faz 13F — Ekran Kartı (GPU) Sürücüsü (`drivers/gpu.rs`):** PCI ekran denetleyici (`0x03`) keşfi (QEMU/Bochs VGA, VirtIO-GPU, Intel, AMD, NVIDIA) ve BAR0 VRAM/IRQ raporlama (`gpu`).
- **Faz 13G — Depolama Sürücüleri (`drivers/storage.rs`):** AHCI SATA, PCI **NVMe (`01:08:02`)** BAR0 MMIO sürüm/kuyruk yoklaması ve canlı **MBR/GPT (`EFI PART`)** bölüm tablosu incelemesi (`storage`).
- **Faz 13H — İşlemci (CPU) Sürücüleri (`drivers/cpu.rs`):** Güvenli `x86_64` `CPUID` üretici/marka/özellik okuma (`SSE2/SSE4.2/AVX/APIC/x2APIC/RDRAND`), `IA32_APIC_BASE` MSR ve canlı **ACPI RSDP -> XSDT/RSDT -> MADT (`"APIC"`)** çok çekirdekli SMP topolojisi (`cpuinfo`).
- **Faz 13I — Giriş Cihazları Sürücüleri (`drivers/usb_xhci.rs`, `drivers/mouse.rs`):** PCI **USB 3.x xHCI (`0C:03:30`)** MMIO + kök port tarama (`usb`, `lspci`), **PS/2 IntelliMouse 4-bayt kaydırma tekerleği** (`ListView` entegrasyonu) ve ayarlanabilir fare hassasiyeti (`50..200%`).
- **Donanım ve Aygıt Yöneticisi (`devices.rs`):** Tüm Faz 13A–13I donanımlarını tek 4 sekmeli Artan UI penceresinde yöneten sistem uygulaması (`open devices`).

---

### Faz 14 — Çökme Koruması, Bağımsız Ring 3 Uygulama Mimarisi ve `.artapp` Formatı (Tamamlandı)
- **Faz 14A — Kod Tabanı ve Arayüzde İngilizce Standardizasyon:** İlerideki çoklu dil (`locales/`) motoru için tüm kaynak kod, çekirdek/kabuk günlükleri ve varsayılan UI metinleri %100 İngilizceye standartlaştırıldı.
- **Faz 14B — Çökme Koruması, Watchdog ve Geri Bildirim Sistemi:** Çekirdek içi sıfır-tahsisli grafik Kurtarma/Panik Ekranı (`kernel/src/crash.rs`), `SYS_REPORT_CRASH` sistem çağrısı, `/Data/Logs/crashes/*.log` kalıcı çökme kayıtları, çöken Ring 3 uygulamasının pencere/SHM otomatik temizliği, Artan 1.0 grafik Çökme Geri Bildirim Diyaloğu (**Restart** / **Close**), `crashtest.artapp` doğrulama aracı ve ANR bekçisi tamamlandı.
- **Faz 14C — Ring 3 Pencere Sunucusu, Paylaşımlı Bellek (`SHM`) ve Artan SDK (`sdk/`):** `SYS_BRK`/`SHM_*`/`WIN_*`/`GET_THEME`/`GET_SYSINFO` sistem çağrıları, HHDM doğrudan `ARGB32` buzlu cam pencere birleştirme (`RemoteWindowApp`), `sdk/libartan` (`#[global_allocator]` + `AppSettings`) + `sdk/libartan-ui` (`ArtanApp`, `ArtanWindow`, `Canvas`, widget seti) ve standart modüler klasör yapısında (`apps/artan_calculator/`) ilk bağımsız Ring 3 grafik uygulaması (**Artan Calculator**) tamamlandı.
- **Faz 14D — `.artapp` Tek Dosyalı Uygulama Formatı ve Dinamik Başlatıcı:** CRC32 doğrulamalı tek dosya ikili konteyner (`shared/src/artapp.rs`: `ArtAppHeader` + `Manifest` + `Elf64` + `IconPng`), `scripts/ArtAppPacker.cs` / `scripts/build-app.ps1` / `tools/artapp-pack` paketleyicileri, çekirdek `.artapp` yükleyicisi (`kernel/src/task/artapp.rs`) ve Başlat Menüsü / Dosya Yöneticisi / Terminal dinamik `.artapp` keşfi tamamlandı.
- **Faz 14E — Yerleşik Uygulamaların `.artapp` Süreçlerine Taşınması:** Tüm masaüstü uygulamaları (`calculator`, `uikit`, `monitor`, `devices`, `filemanager`, `settings`, `terminal`, `crashtest`) bağımsız Ring 3 `.artapp` paketlerine dönüştürüldü, gömülü 48×48 PNG uygulama simgeleriyle donatıldı ve geliştirici belgeleri (`docs/dev/`) eklendi.
- **Faz 14F — `.artloc` Yerelleştirme Sistemi ve SDK Dil API'si:** Sıfır bağımlılıklı `.artloc` v1 biçimi (`shared/src/artloc.rs`), ayrı sistem dil katalogları (`/System/Languages/en-US.artloc`, `/System/Languages/tr-TR.artloc`), dinamik dil keşfi + `en-US` yedek dönüşü (`kernel/src/i18n.rs`), `SYS_GET_LOCALE`/`SYS_TRANSLATE`/`SYS_LIST_LOCALES`/`SYS_GET_EXEC_PATH` sistem çağrıları, canlı `WIN_EVENT_LANG_CHANGED` yayını, `.artapp` içi `section_kind::LOCALES` gömme desteği, Ring 3 `libartan::locale` SDK'sı (`LocaleCatalog`, `tr_sys`, özel uygulama anahtarları, `onLanguageChanged`) ve canlı çoklu dil arayüzü (Ayarlar dil seçici + tüm masaüstü & Ring 3 uygulamaları) tamamlandı.

### Faz 15 — Çekirdek Kurtarma Araçları ve Artan OS Kurucu
- **Faz 15A — Çekirdek Kurtarma Araçları, `fsck` ve Güvenli Önyükleme Kipi (Tamamlandı):** Ring 3 uygulamalardan tamamen bağımsız çekirdek içi **Artan OS Kurtarma Ortamı** (`kernel/src/recovery.rs`: grafik menü + etkileşimli Ring 0 `recovery>` Kurtarma Kabuğu), gerçek **FAT16/FAT32 bütünlük tarayıcısı ve onarıcısı** (`fs::fat::audit_and_repair` + `fsck [repair]`: FAT1/FAT2 ayna onarımı, küme zinciri/döngü/çapraz bağlantı kontrolü, sahipsiz küme geri kazanımı ve VFS iskelet onarımı), `.artapp` (CRC32) / `.artloc` paket doğrulama, UI/otomatik başlatma sıfırlama, çökme günlüğü inceleyici, varsayılan yönetici hesabı kurtarma, `/Data/System/boot_mode.cfg` + `F8`/`F9` erken önyükleme kısayolları ve **Güvenli Önyükleme Kipi (`SAFE MODE` / `GÜVENLİ KİP`)** tamamlandı.
- **Faz 15B — Saf Siyah Önyükleme Animasyonu, Sade Hoş Geldiniz, Güncelleme ve Kapatma/Yeniden Başlatma Ekranları (Tamamlandı):** Düz siyah (`#000000`) arkaplanda Artan logosu + saf tam sayılı Q4 SDF anti-aliased dönen daire halkalı **Önyükleme Animasyonu** (`kernel/src/ui/boot_splash.rs`, ~2.4 sn akıcı zamanlama, `F8` Güvenli Kip / `F9` Kurtarma bilgisi), çevrimdışı sistem güncellemelerine hazır `/Data/System/pending_update.cfg` **Sistem Güncelleme Ekranı**, sade Windows tarzı tema uyumlu **Hoş Geldiniz Karşılama Ekranı** ve aynı sade estetikte tam ekran **`Kapatılıyor...` / `Yeniden başlatılıyor...`** güç geçiş ekranları tamamlandı.
- **Faz 15C — Tam Ekran Köşe-Widget Kilit Ekranı, Çok Kullanıcılı Oturum Yönetimi ve Çekirdek Modernizasyonu (Tamamlandı):** Açık uygulamaları gizleyip yalnızca duvar kağıdı üzerinde çalışan tam ekran **Kilit / Oturum Açma Ekranı** (`lock_screen.rs`) ve tam **Oturumu Kapat / Kullanıcı Değiştir** yaşam döngüsü; 2 kipli (**Panel / Tam Ekran**, **Izgara / Liste**, **A–Z / Düz**, **S/M/L**) **Artan Başlatıcı** (`start_menu.rs`); sürükle-bırak sıralamalı **Dockbar** (`panel.rs`); yüzey bazlı bulanıklık/saydamlık + **Güç Tasarrufu efekt geçersiz kılması**; **8 formatlı çekirdek görsel çözücü paketi (`GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`)** ve tüm sürücüler ile çekirdek alt sistemlerini birleştiren **Merkezi Sabit Mimarisi (`kernel/src/constants.rs`, `kernel/src/ui/constants.rs`)** tamamlandı.
- **Faz 15D — Önyüklenebilir UEFI Live ISO, `ARTAN_LIVE` RAM-Disk, Eksik UI Animasyonları ve Veri Hiyerarşisi (Tamamlandı):** Sıfır dış bağımlılıklı saf C# ECMA-119 ISO9660 + El Torito UEFI (`0xEF`) imaj oluşturucu (`scripts/IsoImageBuilder.cs`, `build.ps1 -Iso`), `BootInfo` v3 üzerinden yazılabilir bellek içi `ARTAN_LIVE` RAM-Disk (`boot/src/main.rs`, `ahci.rs`, `fs/mod.rs`), VirtualBox 7.x uyumluluğu (sınırlı COM1 TX, `vmm.rs` `IA32_EFER.NXE` bit-63 koruması), tüm menü/popup/diyalog/başlatıcı/dock/pencere hover & geçiş animasyonları, standart `/Data/Apps/{app.id}/*` ve `/Data/Logs/{app.id}/log.txt` veri düzeni, `libartan::logger` SDK günlüğü ve iki dilli derleme/VM rehberi (`docs/*/00-build-guide.md`) tamamlandı.
- **Faz 15E — Grafik Artan OS Kurucu (`Artan Installer`), OOBE ve Hibrit USB İmajı (Planlandı — En Son Aşamada Uygulanacak):** Tüm çekirdek, donanım, SDK ve uygulama yenilemeleri tamamlandıktan sonra en son aşamada geliştirilecek; canlı ISO üzerinden hedef SATA/NVMe/VirtualBox VDI diskini bölümlendirme (GPT + FAT32 ESP), biçimlendirme ve sistem kopyalama, ilk kurulum sihirbazı (OOBE: dil, klavye, saat dilimi, yönetici hesabı) ve gerçek donanım USB bellekler için hibrit GPT+ISO (`isohybrid`) imajı.

---

## İleriye Yönelik Geliştirme Planı (Faz 16 – Faz 26)

### Faz 16 — Gerçek Donanım, Çok Çekirdekli Çalışma (SMP) ve Sanallaştırma İyileştirmeleri (Tamamlandı)
- **Faz 16A — Gerçek SMP, Local APIC / I/O APIC ve Yüksek Hassasiyetli Zamanlayıcı (Tamamlandı):** ACPI MADT (`Tip 0/1/2/5`) ve `"HPET"` tablo çözümlemesi (`cpu.rs`), `100 MHz` 64-bit HPET monosayaç (`apic.rs`), çift 8259A PIC'nin tamamen maskelenerek Local APIC + I/O APIC (`IRQ1` Klavye, `IRQ12` Fare) ve HPET kalibreli `100 Hz` LAPIC Zamanlayıcısına (`Vektör 32`) geçiş, `0x8000` 16->32->64-bit trambolin + `INIT-SIPI-SIPI` ile tüm SMP yardımcı çekirdeklerinin (AP) uyandırılması, çekirdek başına bağımsız GDT/TSS/`#DF` IST1 (`gdt::init_ap`) + periyodik LAPIC zamanlayıcı (`Vektör 253`) + IPI iş dağıtımı (`Vektör 254`) ve `cpuinfo`/`smp [ping]` doğrulaması tamamlandı.
- **Faz 16B — USB HID (xHCI) Klavye, Fare ve Mutlak İşaretçi (`USB Tablet`) (Tamamlandı):** Tam bare-metal **USB 3.x xHCI Host Controller + USB HID** yığını (`kernel/src/drivers/usb_xhci.rs`: BIOS `USBLEGSUP` devri, `HCRST`, Scratchpad/DCBAA, 256-TRB Command/Event Ring, Root Hub reset, `Enable Slot`/`Address Device`/`Configure Endpoint`, canlı **HID Report Descriptor çözümleyici**); QEMU `usb-tablet` (`0627:0001`), VirtualBox USB Tablet (`80EE:0021`) ve USB HID klavye/fareler için fare yakalamasız (**Seamless Absolute `0..32767`**) işaretçi (`mouse::inject_absolute`) ve TR-Q/TR-F/US uyumlu USB klavye (`keyboard::inject_usb_hid_report`), `usb` kabuk komutu, Donanım Yöneticisi entegrasyonu ve `build.ps1` varsayılan `-device usb-tablet -device usb-kbd` desteği tamamlandı.
- **Faz 16C — Depolama Genişletmesi (Gerçek NVMe I/O, Legacy ATA/IDE PIO, Birleşik Blok Katmanı ve Tam GPT / `> 2 GiB` FAT32) (Tamamlandı):** Tam bare-metal **PCIe NVMe 1.x** Admin/I/O kuyruk sürücüsü (`kernel/src/drivers/nvme.rs`: `Identify Controller/Namespace`, 512 B/4096 B blok desteği, NVM Read/Write/Flush), VirtualBox varsayılan `PIIX4` IDE uyumlu **Legacy ATA/IDE PIO LBA28/LBA48** sürücüsü (`kernel/src/drivers/ata_ide.rs`), otomatik öncelikli **Birleşik Kök Blok Katmanı** (`AHCI SATA -> PCIe NVMe -> Legacy ATA/IDE -> Live ISO RAM-Disk`), tüm fiziksel disklerde canlı 128-girdili GPT/MBR taraması (`storage.rs`) ve `kernel/src/fs/fat.rs` içinde tam 128-girdili GPT tarayıcı, 64-bit LBA aritmetiği, `O(1)` FAT32 `FSInfo` okuma/senkronizasyonu ile `32 MiB` tekil dosya desteği tamamlandı.
- **Faz 16D — Performanslı Grafik (Dirty-Rect), Çoklu Çözünürlük ve Gerçek DMA Ses (Tamamlandı):**
  - **Dirty-Rect Kısmi Çizim & 64-Bit Fark Tarayıcı:** `Compositor` içine 16 dikdörtgen birleştirmeli `DirtyRegion`, 64-bit (`u64`) çift piksel VRAM fark tarayıcı, `O(1)` lokal imleç/saat çubuğu kısmi çizimi (`render_clock_bar_only`) ve canlı `perf [dirty on|off]` telemetrisi eklendi.
  - **Çalışma Zamanı Çoklu Çözünürlük Değiştirme:** Bochs VBE/BGA (`0x01CE`/`0x01CF`, QEMU VGA & VirtualBox VBoxVGA/VBoxSVGA) ve VMware SVGA II (`15AD:0405`, VirtualBox VMSVGA) donanımsal mod değiştirme (`display.rs`), canlı `Compositor::resize` + `ArtanDesktop::resize` (`1024×768`, `1280×720`, `1600×900`, `1920×1080`), `/Data/System/display.cfg` kalıcılığı ve `display mode <WxH>` komutu tamamlandı.
  - **Intel HDA & AC'97 Donanımsal DMA Ses ve Çok Biçimli Ses Motoru:** `audio.rs` içine Intel HD Audio (`04:03`: Immediate Command + CORB/RIRB AFG/DAC/Pin, 4-girdili BDL `48 kHz 16-bit Stereo` Bus-Master DMA) ve Intel AC'97 (`04:01`: `NAMBAR`/`NABMBAR` BDL DMA); `kernel/src/audio/` altında sıfır bağımlılıklı **çok biçimli ses motoru** (çalınabilir `.wav` 6 alt kodek, tam kayıpsız `.flac`, `.aiff`/`.aif`, `.au`/`.snd`, `.artau`, Ogg-FLAC; tam ID3v2/v1/Vorbis/Opus/MP4 etiket ve üst veri çözümleyici `.mp3`/`.mp2`, `.ogg`/`.oga`, `.opus`, `.m4a`, `.aac`), `SYS_AUDIO_OP (47)`, `libartan::audio_*`, Dosya Yöneticisi `[AUD]`, Spotlight `/Music` desteği ve `build.ps1` `-device hda-duplex` entegrasyonu tamamlandı.

### Faz 17 — Masaüstü Üretkenlik Servisleri ve Artan UI 1.5 Deneyimi (Tamamlandı)
- **Faz 17A — Sistem Panosu (Clipboard) ve Uygulamalar Arası Sürükle-Bırak (Tamamlandı):** Çekirdek genelinde 64 KiB UTF-8/dosya yolu panosu (`SYS_CLIPBOARD_SET`/`GET`, `clip` komutu), Ring 0 `TextBox` + Ring 3 `libartan` / `Terminal` / `Dosya Yöneticisi` / `Hesap Makinesi` (`Ctrl+C`/`V`/`X`) tam paylaşımı ve `SYS_DND_BEGIN` / `SYS_DND_TAKE_DROP` + yüzen buzlu cam sürükleme rozeti ile pencereler arası sürükle-bırak (`Dosya Yöneticisi` -> `Terminal` dosya yolu bırakma) tamamlandı.
- **Faz 17B — Bildirim Merkezi ve Anlık Toast Bildirimleri (Tamamlandı):** Panel sağındaki canlı okunmamış/DND noktalı zil simgesine bağlı buzlu cam **Bildirim Merkezi** çekmecesi (`kernel/src/ui/notifications.rs`: bildirim geçmişi, saat/kaynak etiketi, tekil/toplu temizleme, Rahatsız Etme (*DND*) kipi), ekran köşesinde kayan TTL çubuklu canlı toast bildirimleri, Ring 3 `SYS_NOTIFY (44)` sistem çağrısı + `libartan::notify(...)` API'si ve `notify` kabuk komutu tamamlandı.
- **Faz 17C — Sanal Çalışma Alanları (Workspaces `1–4`), Pencere Tutturma (Snapping), Snap Layouts Menüsü ve Her Zaman Üstte (Tamamlandı):** Üst panelde Artan 1.0 `( (1) 2 3 4 )` çalışma alanı kapsülü (tıklama, tekerlek, `Super/Alt+1..4`, `+Shift` ile pencere taşıma, açık pencere göstergesi), kenar/köşe sürükleme buzlu cam önizlemeli ve `Super`/`Ctrl+Alt+Ok` kısayollu yarım/çeyrek/tam pencere tutturma (`SnapZone`), büyütme butonu üzerinde bekleyince açılan 2×2 **Snap Layouts** buzlu cam yerleşim menüsü (`snap_flyout.rs`: `50/50`, `66/34`, `50/25/25`, 4'lü ızgara), `PIN` rozetli **Her Zaman Üstte**, başlık çubuğu sağ tık pencere menüsü ve `ws`/`snap` komutları tamamlandı.
- **Faz 17D — Genel Arama (Spotlight), Doğal Video Desteği ve Artan Capture (`capture.artapp`) Yüzen Üst Çubuğu (Tamamlandı):** Başlatıcı arama çubuğunda saf tam sayılı anlık matematik hesaplayıcı (`256*4` -> `= 1024`, Enter ile panoya kopyalama + toast), sistem hızlı eylemleri ve canlı kullanıcı dosyası/video araması; sıfır bağımlılıklı saf Rust RGB24 PNG kodlayıcı (`png_encode.rs`), Baseline 4:2:0 JPEG kodlayıcı (`jpeg_encode.rs`) ve çok formatlı çekirdek video motoru (`kernel/src/video/`: `.avi` MJPG/RGB kodlama+çözme, `.mjpeg`/`.mjpg`, `.y4m`, `.artvid`, `.mp4`/`.mov`/`.mkv`/`.webm` başlık çözümleme); `PrintScreen` (`PrtSc`) tuşuyla ekranın üst ortasında çerçevesiz yüzen araç çubuğu olarak açılan bağımsız Ring 3 **Artan Capture (`capture.artapp`)** uygulaması (`[Kamera/Video]`, `Tam Ekran / Alan Seçimi`, `Yakala (PNG) / Kaydet (AVI)`, kayıt sırasında canlı `● REC | Durdur` kapsülü ve `SYS_CAPTURE_CTL`/`SYS_VIDEO_OP` sistem çağrıları) tamamlandı.
- **Faz 17E — Masaüstü Kısayollarının `/Artan/Users/<kullanici>/Desktop` ile Eşitlenmesi ve `.artcut` Kısayol Biçimi (Tamamlandı):** Sıfır ayırmalı `shared/src/artcut.rs` `.artcut` kısayol biçimi, varsayılan masaüstü `.artcut` dosyalarının otomatik oluşturulması, gerçek dosya/klasörlerin ve `.artcut` dosyalarının `DesktopSurface` üzerinde doğrudan gösterilmesi, `fs::desktop_dir_generation()` ile `O(1)` anlık çift yönlü senkronizasyon, masaüstü sağ tık `Yeni Klasör` / `Ekran Görüntüsü` ve **Dosya Yöneticisi** içi `[CUT]` `.artcut` doğrudan başlatma desteği tamamlandı.

### Faz 18 — Tam TCP/IP Ağ Yığını, Kriptografi ve Çevrimiçi Hizmetler (18A–18B Tamamlandı)
- **Faz 18A — Durumlu TCP, DNS Çözümleyici, Ek NIC Sürücüleri ve Soket API'si (Tamamlandı):** `kernel/src/drivers/net/` altında tam durumlu RFC 793/1122 TCP motoru (`tcp.rs`: 3-yollu el sıkışma, `64 KiB` kayan alım penceresi, sırasız segment birleştirme, `1400 B` MSS bölme ve üstel geri çekilmeli RTO yeniden iletim), TTL önbellekli RFC 1035 DNS istemcisi (`dns.rs`), **VirtIO-Net (`virtio_net.rs`)** ve **Realtek `RTL8139/RTL8169/8168` (`rtl81xx.rs`)** DMA ağ kartı sürücüleri, birleşik `NicBackend` soyutlaması, süreç kapanışında otomatik TCP temizliği, Ring 3 `SYS_NET_OP (50)` sistem çağrısı ve `sdk/libartan/src/net.rs` (`TcpStream`, `resolve`, `udp_exchange`, `http_get`, `ntp_sync`) soket SDK'sı tamamlandı.
- **Faz 18B — Saf Rust Kriptografi, TLS 1.3 / HTTPS, SNTP ve Ed25519 Paket İmzalama (Tamamlandı):** Sıfır dış bağımlılıklı `#![no_std]` kriptografi paketi (`kernel/src/crypto/`: FIPS 180-4 `SHA-256`/`SHA-512` + `HMAC`/`HKDF`, RFC 8439 `ChaCha20-Poly1305` AEAD, FIPS 197 + NIST SP 800-38D `AES-128-GCM` AEAD, RFC 7748 `X25519` ECDHE, RFC 8032 `Ed25519` imzalama/doğrulama, donanım `RDRAND`/`RDTSC`/HPET beslemeli ChaCha20 CSPRNG ve açılış RFC/NIST öz-testleri); tam RFC 8446 **TLS 1.3 istemcisi** (`tls.rs`: `TLS_CHACHA20_POLY1305_SHA256` & `TLS_AES_128_GCM_SHA256`, SNI, X.509 CN çıkarımı) ve **HTTP/1.1 + HTTPS istemcisi** (`http.rs`: chunked + yönlendirme); **SNTP (`UDP/123`)** saat eşitleme (`ntp.rs`); `.artapp` `section_kind::SIGNATURE (7)` + `ARTAPP_FLAG_SIGNED` Ed25519 dijital imzalama (`pkg_sign.rs`, `artapp_packer.py`, `ArtAppPacker.cs`, `/Data/System/trusted_keys.cfg`) ve `dns` / `ntp` / `curl` / `crypto` kabuk komutları tamamlandı.
- **Faz 18C — Artan Uygulama Mağazası (`Artan Store`) ve Sistem Güncelleyici (Planlandı):** `.artapp` paketlerini görüntüleme, imza doğrulama, kurma/güncelleme/kaldırma ve `/Data/System/pending_update.cfg` ile entegre sistem güncelleme akışı.

### Faz 19 — Artan UI Gelişmiş Bileşenleri, Özel Pencere Yönetimi ve Yerel `.artapp` Ekosistemi (Tamamlandı)
- **Faz 19A — Artan UI Modüler Bileşen Kiti, Gizlenebilir Başlık Çubuğu (CSD), Boş Alandan Sürükleme ve Özel İmleçler (Tamamlandı):**
  - **Gizlenebilir Pencere Başlık Çubuğu (CSD):** `win_flags::HIDE_TITLEBAR (1 << 5)`, yuvarlatılmış CSD kırpma (`blit_argb_buffer_rounded`), 8 yönlü yeniden boyutlandırma ve `1920×1080` / `12 MiB` SHM desteği eklendi.
  - **SDK Boş Alandan Pencere Taşıma & İmleçler:** `SYS_WIN_CTL (48)` (`BEGIN_DRAG`, `MINIMIZE`, `TOGGLE_MAXIMIZE`, `CLOSE`, `SET_CURSOR`, `TOGGLE_ALWAYS_ON_TOP`, `OPEN_WINDOW_MENU`), `IBeam`/`Hand` imleçleri, `SYS_IMAGE_OP (49)` 8 formatlı çekirdek görsel çözücü sistem çağrısı ve `CsdState` / `DragRegionState` tamamlandı.
  - **Tek Kaynaklı Birleşik Artan UI Çerçevesi (`artan-ui/`):** `kernel/src/ui/kit/` kaldırıldı; tema (`ThemeMode`/`Theme`), tam sayılı animasyon motoru (`animation.rs`), 61 simgelik vektör paketi (`icons.rs`), `UiContext` ve tüm bileşenler (`button`, `card`, `label`, `layout`, `toggle`, `progressbar`, `tabbar`, `scrollview`, `listview`, `tableview`, `textinput`, `textbox`, `textview`, `contextmenu`, `dialog`, `modal`, `toast`, `snapflyout`, `imageview`) tek **`artan-ui`** kütüphanesinde toplandı; Ring 0 kabuk özellikleri ince `kernel/src/ui/bridge.rs` (`KernelPainter`) üzerinden, Ring 3 `.artapp` uygulamaları `sdk/libartan-ui` (`Canvas: UiPainter`) üzerinden doğrudan bu tek kaynağı kullanır.
- **Faz 19B — Yeni Günlük `.artapp` Uygulamaları (Tamamlandı):**
  - Eski `note.artapp` kaldırıldı; 6 yeni CSD + TR/EN `.artloc` destekli yerel uygulama eklendi: **Artan Not Defteri (`notepad.artapp`)**, **Artan Fotoğraflar (`photos.artapp`)**, **Artan Saat (`clock.artapp`)**, **Artan Video Oynatıcı (`video.artapp`)**, **Artan Medya Oynatıcı (`media.artapp`)** ve sıfır bağımlılıklı TAR + ZIP/DEFLATE **Artan Arşiv Yöneticisi (`archive.artapp`)**.
- **Faz 19C — Mevcut Sistem Uygulamalarının Yeniden Yapılması (Artan UI CSD) (Tamamlandı):** **Ayarlar (`settings.artapp` — yeni `Ekran ve Ses` sekmesi dahil)**, **Terminal (`terminal.artapp`)**, **Dosya Yöneticisi (`filemanager.artapp`)** ve **Donanım Yöneticisi (`devices.artapp`)** Artan UI CSD başlık/sekmeler, boş alandan sürükleme ve buzlu cam bileşenleriyle yeniden inşa edildi.
- **Faz 19D — Dosya Türü İlişkilendirmeleri (MIME / Uzantı Eşleme) (Tamamlandı):** Masaüstü (`OpenVfsPath`), Spotlight, **Dosya Yöneticisi** ve kabuk `open <dosya>` komutu genelinde metin/kod -> `notepad.artapp`, 8 formatlı görseller -> `photos.artapp`, videolar -> `video.artapp`, sesler -> `media.artapp`, `.zip`/`.tar` -> `archive.artapp`, `.artapp`/`.artcut` -> doğrudan başlatma kuralları bağlandı.

### Faz 20 — Çoklu Dosya Sistemi (`AFS`, `FAT32`, `NTFS`, `ext4`), Güvenlik Yalıtımı ve Sürüm `1.0.0.2701` (Tamamlandı)
- **Faz 20A — Artan'a Özel Günlüklü `AFS v1` + `FAT32` + `NTFS` + `ext4` ve Dosya İzinleri (Tamamlandı):**
  - **Birleşik Bölüm/Blok Katmanı (`kernel/src/fs/block.rs`):** AHCI SATA, PCIe NVMe, Legacy ATA/IDE, Live RAM ve loopback `.img` imajları üzerinde otomatik MBR/128-girdili GPT/superfloppy tarama ve imza algılama (`ARTANFS1`, `FAT12/16/32`, `NTFS    `, `0xEF53`).
  - **Artan File System v1 (`AFS` — `kernel/src/fs/afs.rs`):** 4 KiB bloklu, birincil + yedek CRC32 süperbloklu, elektrik kesintisine dayanıklı **WAL Günlüklü (`AFSJRNL1`)** ve açılışta otomatik günlük tekrarlı (*crash replay*), 8 doğrudan + 255 dolaylı extent + 128 B satır içi hızlı dosya/sembolik bağlantı destekli, inode başına CRC32 korumalı, POSIX (`mode`, `uid`, `gid`) ve `mkfs afs` / `fsck afs` özellikli Artan'a özel dosya sistemi.
  - **Çoklu Birim `FAT12/16/32` (`fat_vol.rs`), Yerel `NTFS 3.x` (`ntfs.rs`) ve `ext4` (`ext4.rs`):** İkincil bölümlerin `/Volumes/<etiket>` altında otomatik bağlanması; tam R/W + LFN + FSInfo **FAT32**, `$MFT` + USA sektör onarımlı + `$INDEX_ROOT`/`$INDEX_ALLOCATION` B-ağacı + resident/non-resident çoklu-run **NTFS 3.x** (güvenli R/O) ve Extent Tree (`0xF30A`) + klasik blok + hızlı sembolik bağlantı + POSIX izinli R/W **ext4** sürücüleri; `mount`, `unmount`, `mkfs`, `fsck afs`, `stat`, `chmod`, `chown` ve `ln -s` kabuk komutları.
- **Faz 20B — Uygulama Yetki Modeli (Capabilities) ve Bellek Sertleştirme (Tamamlandı):** `.artapp` manifest tabanlı `AppCapabilities` izin denetimi (`/Data/Apps/{app.id}` + `/Data/Logs/{app.id}` + `/Data/Temp` kum havuzu, `storage.write`, `network`, `audio`, `capture`, `process`, `shell.exec`), CSPRNG beslemeli **Ring 3 ASLR** (rastgeleleştirilmiş yığın/heap/SHM tabanları), her görev için donanımsal eşlenmemiş **4 KiB Yığın Koruma Sayfası** (hem Ring 3 kullanıcı yığını hem `0xFFFF_FFFF_B000_0000` çekirdek yığını havuzu), katı **`W^X`** (`ELF` + `vmm::map_user_page_in` denetimi) ve `secinfo` / `caps` telemetrisi.
- **Faz 20C — Sürüm Standardizasyonu (`1.0.0.2701`) ve Otomatik Çoklu Dosya Sistemi Doğrulaması (Tamamlandı):** `artan_shared::ARTAN_OS_VERSION` / `ARTAN_KERNEL_VERSION`, çekirdek açılış/Hakkında/dil paketleri ve tüm 18 `.artapp` manifest dosyası **`1.0.0.2701`** sürümüne eşitlendi (`ver`/`uname`); QEMU'da tek oturumda `AFS`, `FAT32`, `NTFS` ve `ext4` bölümleri, WAL kurtarma, ASLR ve yetki yalıtımı canlı olarak doğrulandı (`docs/*/20-afs-multifs-and-security.md`).

### Faz 21 — Modüler `.artdrv` Sürücü Mimarisi, Çekirdek Sürücü Yöneticisi ve Sürücü SDK'sı (Tamamlandı)
- **`.artdrv` v1 Kapsayıcı & Ed25519 Güven Zinciri (Tamamlandı):** `shared/src/artdrv.rs` (`ARTDRV\0\x01`, CRC32, `MANIFEST`/`ELF64`/`FIRMWARE`/`CONFIG`/`SIGNATURE`), `ARTDRV-ED25519-V1\0` dijital imza doğrulaması (`pkg_sign.rs`) ve bit-özdeş `scripts/lib/artdrv_packer.py` / `scripts/dotnet/ArtDrvPacker.cs` ile `scripts/build-drv.{py,ps1,bat,sh}` araçları tamamlandı.
- **Çekirdek Sürücü Yöneticisi & Donanım Kum Havuzu (`SYS_DRV_OP = 51`) (Tamamlandı):** `/System/Drivers/*.artdrv` (Sistem) ve `/Artan/Drivers/*.artdrv` (3. Parti) otomatik tarama/yükleme, PID başına en az yetkili PCI/BAR MMIO/bitişik `< 4 GiB` DMA/I/O port/firmware izinleri, çökme/çıkışta otomatik kaynak geri alma, `drv <list|info|verify|load|unload|install|scan>` komutları ve Donanım Yöneticisi entegrasyonu tamamlandı.
- **Resmî Sürücü SDK'sı (`sdk/libartan-drv`), Hibrit Sistem `.artdrv` Sürücüleri ve Sistem Hizmeti Koruması (Tamamlandı):** `ArtanDriver`, `DriverContext`, `MmioRegion`, RAII `DmaBuffer`, `driver_main!` ve sınıf köprüsü (`PUBLISH_STATE`/`POLL_WORK`/`COMPLETE_WORK`/`GET_PCI_IO_BAR`); çekirdekten ayrılan 9 sistem sürücüsü (`bluetooth`, `battery`, `gpu`, `display_modeset`, `audio_hda`, `net_e1000`, `net_virtio`, `net_rtl81xx`, `usb_xhci`), `sys_telemetry.artdrv`, 3. parti `sample_vendor_gpu.artdrv`, statik `loaded.txt` temizliği, doğrudan `kill`/`SYS_KILL_TASK` koruma kilidi (`SYSCALL_ERR_PROTECTED` + uyarı toast'ı), `service <list|start|stop|restart>` komutları ve **Sistem Monitörü (`monitor.artapp`)** **İşlemler (`[SVC]`, koruma uyarı diyaloğu) + Hizmetler (`Başlat`/`Durdur`/`Yeniden Başlat`)** yönetimi tamamlandı (`docs/dev/DRIVER_SDK_GUIDE.md`, `docs/tr/21-driver-architecture-artdrv.md`).

### Faz 22 — Hibrit Masaüstü Kabuğu Mimarisi (`desktop.artapp` & `shell.artapp`) ve Artan Sans Tipografi (Tamamlandı)
- **Aşama 1 & Aşama A — Layer-Shell Protokolü (`SYS_SHELL_OP = 52`), Shell Watchdog ve Ring 3 `desktop.artapp` (Tamamlandı):** Kompozitör (`blur`/gölge/dirty-rect), `WindowManager`, `BootSplash` ve `LockScreen` Ring 0'da korunarak Masaüstü Çalışma Alanı (`.artcut` + `/Desktop` O(1) eşitlemesi, marquee çoklu seçim, grup simge sürükleme, `Enter`/`Delete`/`Ctrl+A`, yerel sağ tık menüsü, canlı çözünürlük/tema/dil uyumu ve `/System/ui/Icons/*.png` Ring 3 simge önbelleği) izole `/System/Apps/desktop.artapp` (`LAYER_BACKGROUND`, `AppCapabilities::SYSTEM_SHELL`) uygulamasına taşındı (`docs/tr/22-hybrid-desktop-shell.md`).
- **Aşama B — Ring 3 Panel / Dockbar, 2 Kipli Başlatıcı/Spotlight, Gruplanmış Pencere Önizlemeleri ve Açılır Paneller (`shell.artapp`) (Tamamlandı):** Üst durum çubuğu, yüzen Dockbar (yatay sürükle-sırala, sabit/açık pencere birleşimi, aynı uygulamanın çoklu pencerelerini tek simgede gruplama + yan yana canlı çoklu önizleme kartları, çalışma alanı kapsülü), 2 kipli Başlatıcı + saf tam sayılı Spotlight arama (`256*4` + VFS dosya araması), Hızlı Ayarlar (2×3 kutucuk + canlı Ses/Parlaklık kaydırıcıları), Takvim ve Bildirim Merkezi / canlı Toast'lar izole `/System/Apps/shell.artapp` (`LAYER_PANEL`) hizmetine taşındı; `SET_REGIONS` (`ShellRegion`) ile Ring 0'da gerçek buzlu cam bulanıklığı + yalnızca etkin alt dikdörtgen bliti, bağımsız `[SVC]` koruması ve `shell [desktop|panel] <status|start|stop|restart|crash-test>` Watchdog kurtarması tamamlandı.
- **Aşama C — 5 Ağırlıklı Modern `Artan Sans` Yazı Tipi Ailesi, Sistem Geneli Yazı Boyutu ve 50 FPS Kesmesiz Önyükleme Animasyonu (Tamamlandı):** Eski bitmap yazı tipi profilleri kaldırılarak yumuşak köşeli 5 ağırlıklı **Artan Sans** TrueType ailesi (`Light`, `Regular`, `Medium`, `SemiBold`, `Bold` — SIL OFL 1.1, tam Türkçe UTF-8 + `₺`/`✓`) sistem varsayılanı yapıldı; `/Data/System/font.cfg` kalıcı sistem geneli **Yazı Tipi Boyutu (`Küçük` / `Orta` / `Büyük` / `Çok Büyük`)** ve `WIN_EVENT_FONT_CHANGED` canlı ölçeklemesi eklendi; erken önyükleme `ArtanSans.ttf` + `artan-icon.png` çekirdeğe gömülerek açılışta font/logo sıçraması giderildi ve kilit-serbest **50 FPS IRQ0 arka plan dönen halkası** ile yükleme sırasındaki donmalar tamamen ortadan kaldırıldı.

---

## Yeni Nesil Geliştirme Planı (Faz 23 – Faz 26 & Son Dağıtım)

### Faz 23 — Masaüstü Üretkenlik 2.0, Çoklu Ses/Medya ve Kişiselleştirme (Planlandı)
- **Faz 23A — Çöp Kutusu, Gelişmiş Dosya Yöneticisi ve Akıllı Terminal:** Kullanıcı başına `/Artan/Users/<kullanici>/.Trash` **Çöp Kutusu** (masaüstü simgesi, geri yükleme, boşaltma); Dosya Yöneticisi'nde canlı görsel küçük resimleri, klasör içi arama, çoklu seçim ve kopyala/kes/yapıştır ilerleme çubuğu; Terminal'de POSIX tarzı borulama ve yönlendirme (`cmd1 | cmd2`, `>`, `>>`), `Tab` otomatik tamamlama ve kalıcı komut geçmişi.
- **Faz 23B — Saf Rust Gerçek MP3 / Ogg Vorbis Çözücüleri, Çoklu Akış Ses Mikseri ve Mikrofon Girişi:** Yalnızca üst veri okuyan `.mp3` (MPEG-1 Layer III) ve `.ogg` (Vorbis) motorlarının tam sabit noktalı çalınabilir ses çözücülerine yükseltilmesi; birden fazla uygulamanın aynı anda ses çalabilmesi için çekirdek yazılım PCM mikseri + uygulama bazlı ses düzeyi kontrolü; Intel HDA mikrofon kaydı (`capture.artapp` sesli ekran kaydı entegrasyonu).
- **Faz 23C — Tema Stüdyosu (`.arttheme`), Özel Vurgu Renkleri ve VirtIO-GPU 2D `.artdrv`:** Ayarlar içinde özel vurgu rengi seçici, paylaşılabilir `.arttheme` tema paketleri ve zamanlı duvar kağıdı slayt gösterisi; donanım imleçli ve hızlı taramalı **VirtIO-GPU 2D (`1AF4:1050`)** `.artdrv` ekran sürücüsü ile çoklu monitör altyapı hazırlığı.

### Faz 24 — Güvenli Web Motoru, Artan Tarayıcı ve Artan Store Ekosistemi (Planlandı)
- **Faz 24A — Tam TLS 1.3 Sertifika Zinciri Doğrulama, IPv6 ve Ağ Yöneticisi Arayüzü:** Gömülü Kök CA deposu (`/System/Security/roots.ca`) üzerinde saf Rust `RSA-PSS` / `ECDSA P-256` X.509 sertifika zinciri, SAN alan adı ve geçerlilik tarihi doğrulaması; IPv6 (NDP/SLAAC + ICMPv6) yığını; Ayarlar ve Hızlı Ayarlar içinde ayrıntılı **Ağ Yöneticisi** (Ethernet/Wi-Fi profil, DNS, bağlantı hızı ve tanılama).
- **Faz 24B — Sıfır Bağımlılıklı Artan Web Tarayıcısı (`browser.artapp`):** Saf Rust HTML5 ayrıştırıcı, DOM ağacı ve CSS Block/Flexbox yerleşim motoru (`artan-web`) üzerine kurulu, Artan UI CSD Chrome tarzı sekmeli pencereye sahip yerel tarayıcı; TLS 1.3 HTTPS sayfa yükleme, satır içi görsel (`PNG`/`JPEG`/`WebP`/`GIF`), tıklanabilir bağlantılar, temel formlar, yer imleri ve geçmiş.
- **Faz 24C (Faz 18C) — Artan Uygulama Mağazası (`store.artapp`) ve OTA Sistem Güncelleyici:** Doğrulanmış HTTPS üzerinden çevrimiçi/yerel `.artapp` ve `.artdrv` kataloğu, `/Data/System/trusted_keys.cfg` ile Ed25519 imza denetimi, tek tıkla kurma/güncelleme/kaldırma ve Faz 15B Sistem Güncelleme Ekranına (`/Data/System/pending_update.cfg`) kesintisiz yeniden başlatma entegrasyonu.

### Faz 25 — Gerçek Çok Çekirdekli (SMP) Zamanlayıcı, USB Depolama ve Güvenlik 2.0 (Planlandı)
- **Faz 25A — Gerçek Çok Çekirdekli AP Zamanlayıcı ve Donanım Güvenlik Sertleştirme:** Çekirdek başına çalışma kuyrukları (*per-CPU runqueues*) ve iş çalma (*work stealing*) ile Ring 3 uygulamalarının tüm AP çekirdeklerinde gerçek paralel yürütülmesi; `CR4.SMEP`/`SMAP` CPU sertleştirmesi ve `FSGSBASE` iş parçacığı yerel depolaması; uygulamaların hassas izin (`network`, `storage.write`, `audio`, `capture`) taleplerinde kullanıcı onaylı **Etkileşimli İzin Diyaloğu**; `ChaCha20-Poly1305` tabanlı isteğe bağlı **Şifreli AFS Kullanıcı Kasası**.
- **Faz 25B — Tak-Çalıştır USB Depolama (BOT/UAS) ve Gerçek ACPI Donanım Telemetrisi:** `usb_xhci` üzerinden **USB Mass Storage (SCSI Bulk-Only / UAS)** flash bellek desteği, `/Volumes/USB*` otomatik bağlama ve panelde güvenli çıkar simgesi; gerçek ACPI AML `_BST`/`_BIF`/`_TMP` batarya yüzdesi ile işlemci sıcaklık okumaları; USB Ses / USB Kamera (UVC) altyapısı.

### Faz 26 — Geliştirici Ekosistemi, Otomasyon ve WebAssembly (WASI) Kum Havuzu (Planlandı)
- **Faz 26A — Artan Betik Motoru (`.artsh`) ve Zamanlanmış Görev Yöneticisi (`artand`):** Değişkenler, koşullu ifadeler, döngüler ve çıkış kodları içeren hafif kabuk betik dili ile sistem/kullanıcı arka plan zamanlayıcısı (Sistem Monitörü Hizmetler sekmesine entegre).
- **Faz 26B — Artan Code (`code.artapp`) ve Canlı UI / Performans Profilleyici:** Rust, C, JSON, Markdown ve `.artloc` için sözdizimi vurgulu, klasör ağaçlı, sekmeli ve yerleşik terminalli CSD kod düzenleyici; kompozitör FPS, dirty-rect ısı haritası, IPC gecikmesi ve bellek dağılımını gösteren **Artan Profilleyici** ile `artan-sdk new` proje şablon aracı.
- **Faz 26C — Taşınabilir WebAssembly / WASI Çalışma Zamanı (`artan-wasm`):** Sıfır dış bağımlılıklı saf Rust `Wasm MVP + WASI preview1` bayt kodu yorumlayıcısı ile 3. parti taşınabilir araçların, kütüphanelerin ve mini oyunların `x86_64-unknown-none` için yeniden derlenmeden güvenli kum havuzunda çalışması.

---

## Önerilen Öncelik Sırası

| Öncelik | Hedef | Neden Önemli? |
| --- | --- | --- |
| **1 (Tamamlandı)** | **Faz 16D (Dirty-Rect FPS)** + **Faz 17A–17E (Pano/DnD, Bildirimler, Workspaces/Snap Layouts, Spotlight/PNG, `.artcut` Masaüstü Eşitleme)** | Tamamlandı — tüm Faz 17 masaüstü üretkenlik servisleri, kısmi çizim optimizasyonu ve canlı masaüstü klasör eşitlemesi etkin. |
| **2 (Tamamlandı)** | **Faz 16A–16D (Gerçek SMP/APIC/HPET, USB xHCI/HID Tablet, NVMe/ATA-IDE/GPT, Çoklu Çözünürlük & HDA/AC'97 DMA Ses)** | Tamamlandı — 4+ çekirdekli SMP, APIC/HPET, fare yakalamasız USB Tablet, AHCI/NVMe/ATA-IDE kök önyükleme, `1024×768–1920×1080` canlı mod değiştirme ve donanımsal DMA ses etkin. |
| **3 (Tamamlandı)** | **Faz 19A (Artan UI Kit + CSD Başlık + Boş Alan Sürükleme)** + **Faz 19B–19D (Yeni & Yeniden Yapılan Uygulamalar, MIME)** | Tamamlandı — Chrome tarzı CSD pencereler, boş alandan sürükleme, 6 yeni uygulama (`notepad`, `photos`, `clock`, `video`, `media`, `archive`), yenilenmiş 4 sistem uygulaması ve sistem geneli MIME eşleme etkin. |
| **4 (Tamamlandı)** | **Faz 18A–18B (TCP/DNS/NIC/TLS 1.3/Ed25519)** + **Faz 20A–20C (`AFS`/`FAT32`/`NTFS`/`ext4`, Capabilities/ASLR/`W^X`, `1.0.0.2701`)** + **Faz 21 (`.artdrv`)** + **Faz 22 (Hibrit Kabuk & `Artan Sans`)** | Tamamlandı — internet/TLS 1.3/Ed25519, çoklu dosya sistemi, bellek sertleştirme, `.artdrv` sürücü mimarisi, Ring 3 hibrit kabuk (`desktop.artapp` + `shell.artapp`), 5 ağırlıklı `Artan Sans` ve 50 FPS önyükleme animasyonu etkin. |
| **5 (Sıradaki Öneri)** | **Faz 23 — Masaüstü Üretkenlik 2.0, Çoklu Ses/Medya ve Kişiselleştirme (23A–23C)** | Günlük kullanımda hemen hissedilen yüksek etki: Çöp Kutusu, Dosya Yöneticisi küçük resim/arama, Terminal pipe/tab-tamamlama, gerçek MP3/Vorbis + çoklu ses mikseri, özel vurgu/tema stüdyosu ve VirtIO-GPU 2D `.artdrv`. |
| **6** | **Faz 24 — Güvenli Web Motoru, Artan Tarayıcı (`browser.artapp`) ve Artan Store (`store.artapp` / 18C)** | TLS 1.3 tam CA zinciri doğrulaması ile güvenli ağ temeli, Artan OS'un ilk yerel web tarayıcısı ve imzalı uygulama/sürücü mağazası + OTA güncelleyici. |
| **7** | **Faz 25 — Gerçek Çok Çekirdekli (SMP) Zamanlayıcı, USB Depolama (BOT/UAS) ve Güvenlik 2.0** | Gerçek donanımda yüksek performanslı paralel işlem yürütme, tak-çalıştır USB flash bellekler, gerçek ACPI batarya/termal okuması, etkileşimli izin diyalogları ve şifreli `AFS` kasası. |
| **8** | **Faz 26 — Geliştirici Ekosistemi (`code.artapp`, Profilleyici), `.artsh` Otomasyon ve `artan-wasm` (WASI)** | Üçüncü parti geliştiriciler için eksiksiz yerleşik IDE, performans araçları, betik otomasyonu ve taşınabilir WebAssembly uygulama ekosistemi. |
| **9 (Son Aşama)** | **Faz 15E — Grafik Artan OS Kurucu (`Artan Installer`), OOBE ve Hibrit USB İmajı (`isohybrid`)** | Önceki karar gereği en son aşamada: tüm özellikler oturduktan sonra tek tıklamalı gerçek disk kurulumu, ilk başlangıç kurulum sihirbazı (OOBE) ve gerçek PC'lerde önyüklenebilir USB dağıtımı. |
