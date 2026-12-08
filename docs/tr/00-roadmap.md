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

### Faz 7A — Görsel Çözücü (PNG/JPEG) ve Artan UI Efekt Motoru (Tamamlandı)
- Sıfırdan `#![no_std]` **PNG** (Zlib/DEFLATE + 5 tarama filtresi + RGBA8888 alfa) ve **JPEG** (Baseline `SOF0` + Progressive `SOF2` DCT, `4:2:0`/`4:4:4`) çözücüleri ile pürüzsüz alan-ortalamalı ölçekleme (`scale_smooth`).
- **Artan UI Efekt Motoru (`effects.rs`):** O(1) kayan pencereli ayrılabilir buzlu cam bulanıklığı (*frosted backdrop blur*), alfa saydamlık harmanlama, çok katmanlı yumuşak pencere gölgeleri, yuvarlatılmış köşeler ve cam yansıma (*specular highlight*) profilleri.
- Üst barda gerçek `artan-icon.png` gösterimi, **Dosya Yöneticisi** içinde canlı PNG/JPEG küçük resim önizlemesi ve kabukta `imginfo` / `fx` komutları.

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

### Faz 7E — Artan UI Sistem Bileşen Kütüphanesi (Tamamlandı)
- Tekrar kullanılabilir yerel **Artan UI** bileşen ağacı (`kernel/src/ui/kit/`), istemci fare yakalama/hover ve klavye gezinme desteği: `Button`, `TextBox`, `CheckBox`, `ToggleSwitch`, `SelectBox`, `Slider`, `ProgressBar`, `TabBar` ve `ListView`.
- 3 sekmeli canlı efekt/animasyon kaydırıcılı **Görünüm ve Duvar Kağıdı** (`SettingsApp`) entegrasyonu ve etkileşimli **Artan UI Bileşen Vitrini** (`open uikit`) uygulaması.
