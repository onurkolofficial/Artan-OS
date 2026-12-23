# Artan OS — Faz 6: Kalıcı Disk Yazma (AHCI `WRITE DMA` + Yazılabilir FAT16/FAT32)

Bu belge, **Faz 6** kapsamında sıfırdan geliştirilen **AHCI SATA DMA yazma/önbellek boşaltma**, **yazılabilir FAT16/FAT32 dosya sistemi**, **gerçek ham disk imajı (`artan-disk.img`)** ve görsel varlık (`assets/`) düzenini açıklar.

## 1. Görsel Varlıkların Düzenlenmesi (`assets/` -> `/System/ui/*`)

- Depo kök dizini sade tutularak görsel kaynaklar iki alt klasöre ayrıldı:
  - `assets/Images/`: `logo.png`, `artan-icon.png` -> Disk imajında `/System/ui/Images/` altına yerleştirilir.
  - `assets/Wallpapers/`: `wallpaper_01.jpg`..`wallpaper_09.jpg` ve `wallpaper-licenses.txt` -> Disk imajında `/System/ui/Wallpapers/` altına yerleştirilir.

## 2. AHCI SATA `WRITE DMA` ve `FLUSH CACHE` (`kernel/src/drivers/ahci.rs`)

- **Komut Başlığı Yönü (`W = 1 << 6`):** Yazma işlemlerinde `HbaCmdHeader::flags` içinde bit 6 (`Host-to-Device`) etkinleştirilir ve veri transferden önce 4 KiB PMM DMA tamponuna kopyalanır.
- **LBA48 / LBA28 Yazma Komutları:** Sürücü kapasitesine göre `ATA_CMD_WRITE_DMA_EXT` (`0x35`) veya `ATA_CMD_WRITE_DMA_28` (`0xCA`) kullanılır; disk sınır aşımı denetimi yapılır.
- **Donanım Önbellek Boşaltma:** Dosya ve dizin güncellemelerinin fiziksel diske anında işlenmesi için `ATA_CMD_FLUSH_CACHE_EXT` (`0xEA`) / `ATA_CMD_FLUSH_CACHE` (`0xE7`) desteği eklendi.

## 3. Yazılabilir FAT16 / FAT32 Sürücüsü (`kernel/src/fs/fat.rs`)

- **İkiz FAT Tablo Güncellemesi:** Küme (`cluster`) tahsisi ve serbest bırakma işlemleri diskteki tüm FAT kopyalarına (`FAT #0`, `FAT #1`) eşzamanlı yazılır.
- **Copy-on-Write Dosya Güncelleme:** Mevcut bir dosyanın üzerine yazılırken önce yeni veri küme zinciri tahsis edilip diske yazılır, ardından dizin kaydı güncellenir ve en son eski küme zinciri serbest bırakılır.
- **Büyük/Küçük Harf Korumalı VFAT LFN:** Uzun ve karma harfli dosya/klasör adları (`ReadMe.txt`, `notes.txt`, `wallpaper-licenses.txt` vb.) standart UTF-16LE `LFN` (`0x0F`) kayıtları ve benzersiz `8.3` kısa ad sağlama toplamı (`checksum`) ile oluşturulur.
- **Alt Dizin Büyütme ve Silme:** `create_dir` yeni dizin kümesine standart `.` ve `..` kayıtlarını yazar; `remove` ise hem `LFN` hem `8.3` yuvalarını `0xE5` ile işaretleyip küme zincirini geri kazandırır.

## 4. Kalıcı VFS Yönlendirmesi, Sistem Çağrıları ve `note.elf`

- **Kalıcı ve Geçici Alan Ayrımı:**
  - `/Artan/*` (`/Artan/Users`, `/Artan/Apps`), `/Data/Artan`, `/Data/System`, `/System/Logs`, `/System/ui/Themes` -> **Doğrudan kalıcı AHCI SATA FAT diskine** yazılır.
  - `/Data/Temp` -> **Geçici `RamFS` (RAM)** üzerinde tutulur; her yeniden başlatmada temiz başlar.
  - `/Boot`, `/System/Apps`, `/System/Drivers`, `/System/ui/{Images,Wallpapers,Cursors}` -> Salt-okunur korumalıdır.
- **Yeni Sistem Çağrıları:** `SYS_MKDIR (9)`, `SYS_REMOVE (10)` ve `SYS_SYNC (11)` çekirdeğe ve `libartan`'a eklendi.
- **Ring 3 Kalıcı Not Uygulaması (`/Artan/Apps/note.elf`):** Kullanıcı kipinden `/Artan/Users/notes.txt` dosyasına zaman damgalı kalıcı not ekler, okur ve temizler.

## 5. Gerçek `64 MiB` Disk İmajı (`scripts/FatDiskBuilder.cs` & `scripts/build.ps1`)

- Yönetici (`Admin`) izni gerektirmeden standart MBR (`0xEF` EFI Sistem Bölümü, `LBA 2048`) + VFAT `FAT16` formatında `build/artan-disk.img` (`64 MiB`) üretilir.
- Kod yeniden derlendiğinde (`.\scripts\build.ps1`) mevcut imajdaki `/Artan/Users`, `/Data/Artan`, `/Data/System` ve `/System/Logs` verileri otomatik korunur (`-ResetDisk` ile sıfırlanabilir, `-BootOnly` ile derlemeden doğrudan mevcut diskten başlatılabilir).
