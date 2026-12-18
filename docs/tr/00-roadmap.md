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
- Sıfırdan saf tam sayılı `#![no_std]` **8 formatlı görsel çözücü paketi (`kernel/src/ui/image/`)**: **PNG** (Zlib/DEFLATE), **JPEG** (Baseline `SOF0` + Progressive `SOF2`), **GIF** (`GIF87a/89a` LZW + çok kareli `AnimatedImage`), **WebP** (kayıpsız `VP8L` RFC 9649 + kayıplı `VP8 ` RFC 6386 + `VP8X`/`ALPH`/`ANMF`), **BMP** (`CORE`–`V5`, `RLE8`/`RLE4`/`BITFIELDS`), **ICO/CUR**, **TGA** (ham/RLE) ve **PNM (`P1`–`P6`)** ile pürüzsüz alan-ortalamalı (`scale_smooth`) ve bikübik (`scale_cover`) ölçekleme.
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
- **Faz 15D — Artan OS Kurucu ve ISO/USB İmajı (Planlandı):** Grafik **Artan OS Kurucu** ve gerçek donanım için önyüklenebilir ISO/USB imajı.
