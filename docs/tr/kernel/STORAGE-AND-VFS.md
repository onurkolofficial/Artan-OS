# Artan OS — Depolama Denetleyicileri, Çoklu FS ve Birleşik VFS (`1.0.0.2701`)

Bu belge, **Artan OS** çekirdeğindeki birleşik depolama blok katmanını (`AHCI SATA`, `PCIe NVMe`, `Legacy ATA/IDE`, `Live ISO RAM-Disk`, `Loopback`), çoklu dosya sistemi sürücülerini (`AFS`, `FAT12/16/32`, `NTFS 3.x`, `ext4`, `RamFS`), **`/Volumes/*` bağlama politikasını** ve harici/USB disk davranışını açıklar.

---

## 1. Depolama Denetleyicileri ve Birleşik `BlockDevice` Katmanı

`kernel/src/drivers/` ve `kernel/src/fs/block.rs` içindeki blok katmanı, tüm dosya sistemi sürücülerini alttaki donanım denetleyicisinden soyutlar:

| Denetleyici / Arka Uç | Kaynak Dosya | Kısa Ad | Özellikler |
| :--- | :--- | :--- | :--- |
| **AHCI 1.3 SATA DMA** | `kernel/src/drivers/ahci.rs` | `sata0` | PCI `01:06:01` taraması, 64-bit Bus Master DMA, 16-PRDT scatter-gather (`64 KiB` dilim), `LBA48`/`LBA28` okuma/yazma ve `FLUSH CACHE` |
| **PCIe NVMe** | `kernel/src/drivers/nvme.rs` | `nvme0` | PCI `01:08:02` Admin/I/O kuyrukları, Namespace 1 (`NSID 1`) blok okuma/yazma ve önbellek boşaltma |
| **Legacy ATA / PIIX4 IDE** | `kernel/src/drivers/ata_ide.rs` | `ide0` | Birincil/ikincil kanal PIO `LBA28`/`LBA48` disk erişimi |
| **Live ISO RAM-Disk** | `kernel/src/drivers/ahci.rs` | `ramdisk0` | Canlı ISO önyüklemesinde bellek destekli kök disk yedeği |
| **Loopback / Bellek İmajı** | `kernel/src/fs/block.rs` | `loop` | Çalışma zamanında `mount <imaj> <yol>` ile bağlanan `.img` dosya imajları |
| **USB Depolama (BOT/SCSI)** | `drivers/artan_drv_usb_xhci`, `kernel/src/drivers/usb_xhci.rs` | `usb0`–`usb7` | **Etkin (Faz 25B):** xHCI Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), sıcak tak-çıkar `/Volumes/<etiket>` otomatik bağlama ve `eject` güvenli çıkar |

### Otomatik Bölüm ve Dosya Sistemi Tarama (`block::scan_all_partitions`)

Açılış sırasında tüm algılanan fiziksel disklerde sırayla aşağıdaki bölüm tabloları taranır:

1. **GPT (`EFI PART`, LBA 1):** 128 girdiye kadar tüm bölümler taranır; UTF-16LE GPT bölüm adı etiket yedeği olarak okunur.
2. **MBR (`0x1BE..0x1FE`, LBA 0):** Tüm geçerli birincil bölümler algılanır.
3. **Ham *Superfloppy*:** Bölüm tablosu olmadan doğrudan LBA 0'da başlayan dosya sistemleri tanınır.

Her bölümün ilk `2 KiB` verisi (`probe_fs_and_label`) okunarak dosya sistemi imzası (`AFS`, `ext4`, `NTFS 3.x`, `FAT12/16/32`) otomatik sınıflandırılır.

---

## 2. Birleşik VFS Hiyerarşisi (`kernel/src/fs/mod.rs`)

Artan OS, sürücü harfleri (`C:`, `D:`) yerine tek bir POSIX-uyumlu kök ağaç kullanır:

| Bağlama Noktası | Arka Uç | Erişim | Amaç |
| :--- | :--- | :--- | :--- |
| `/` | Yerel Günlüklü **`AFS`** (`ARTAN_OS`, 131 MiB) *(Live ISO'da FAT yedeği)* | **R/W** | Sistem (`/System`), kullanıcılar (`/Artan/Users`), uygulama verileri (`/Data/Apps`) ve loglar (`/Data/Logs`) |
| *(Ring 0 İç)* | Gizli Yerel Günlüklü **`AFS`** (`ARTAN_RECOVERY`, 64 MiB, MBR `0x27`) | **Yalnızca Çekirdek (`RECOVERY_AFS`)** | Temiz fabrika sistem imajı (`/factory`), geri yükleme noktaları (`/snapshots`), çevrimdışı işlem kuyruğu (`pending_op.cfg`) ve gelecek `/updates` — `/Volumes`, Dosya Yöneticisi ve Ring 3 uygulamalardan tamamen gizlidir |
| `/Data/Temp` | **`RamFS`** (`ramfs.rs`) | **R/W (Geçici)** | Her yeniden başlatmada temizlenen bellek içi geçici çalışma alanı |
| `/Volumes/<etiket>` | `AFS`, `FAT12/16/32`, `NTFS 3.x`, `ext4` | FS'e göre **R/W** veya **R/O** | Kök ve kurtarma dışındaki tüm ikincil bölümler, ikinci sabit diskler, loopback imajları ve USB sürücüler |

### `/Volumes/<etiket>` İsimlendirme Önceliği

`auto_mount_secondary_partitions()` her ikincil bölüm için benzersiz bağlama adını şu sırayla belirler:

1. **Dosya sistemi birim etiketi** (`AFS` süperblok etiketi, `FAT` BPB etiketi, `ext4` süperblok etiketi, `NTFS` `$VOLUME_NAME`).
2. **GPT UTF-16LE bölüm adı** (dosya sistemi etiketi boşsa).
3. **Denetleyici + bölüm yedeği:** `<denetleyici>p<bölüm>` (ör. `sata0p2`, `nvme0p1`, `ide0p1`).
4. **Çakışma çözümü:** Aynı etikette ikinci bir birim varsa otomatik olarak `_<bölüm_no>` soneki eklenir (ör. `DATA_2`).

---

## 3. Harici Diskler, İkincil Sabit Diskler ve USB Bellekler

**Evet — Artan OS'ta sisteme bağlanan tüm ikincil sabit diskler, harici diskler ve USB depolama birimleri `/Volumes/<etiket>` altında bağlanır** ve otomatik olarak:
- **Dosya Yöneticisi** sol kenar çubuğundaki **`SÜRÜCÜLER`** kategorisinde,
- **Sistem Ayarları → Depolama** sayfasındaki depolama birimi seçim kutusunda (`mount raw` telemetrisi üzerinden) görünür.

### Güncel Durum (`1.0.0.2701`) vs Faz 25B Planı

| Senaryo | `1.0.0.2701` Durumu | Bağlama Yolu |
| :--- | :--- | :--- |
| **Açılışta takılı farklı veri yolundaki ikinci disk** *(ör. SATA kök + NVMe veya ATA/IDE disk)* | **Etkin** — açılışta otomatik taranır ve bağlanır | `/Volumes/<etiket>` (veya `nvme0p1` / `ide0p1`) |
| **Aynı diskteki ek bölümler** *(AFS, FAT32, NTFS, ext4)* | **Etkin** — açılışta otomatik bağlanır | `/Volumes/<etiket>` |
| **Çalışma zamanı disk imajları (`.img`)** | **Etkin** — `mount <imaj> /Volumes/<ad>` ve `unmount` | `/Volumes/<ad>` |
| **Tak-çalıştır USB Bellek / Harici USB Disk (BOT/SCSI)** | **Etkin (Faz 25B)** — `usb_xhci.artdrv` xHCI Bulk + SCSI ile otomatik tanır, `DiskKind::Usb(0..7)` üzerinden VFS'ye sıcak bağlar ve Dosya Yöneticisi'nde canlı günceller | `/Volumes/<etiket>` *(etiketsizse `/Volumes/USB*`)* + `eject` güvenli çıkar (`SYNCHRONIZE CACHE(10)`) |
| **Çok portlu SATA (`sata1`, `sata2`) ve sıcak disk yeniden tarama** | **Faz 25B (Planlanan)** — şu an her denetleyici türünde ilk aktif disk taranır | `/Volumes/<etiket>` |

---

## 4. Gizli Önyükleme, Firmware ve Kurtarma Bölümleri (`ARTAN_EFI` ve `ARTAN_RECOVERY`)

**256 MiB 3 bölümlü Hibrit UEFI + AFS + Kurtarma** sistem diskinde (`scripts/lib/afs_disk.py`):
- **Bölüm 1 (`ARTAN_EFI`, 60 MiB FAT16, `0xEF`):** Önyükleyici bakımı (`os-detector sync`, `mount`) için `/Volumes/ARTAN_EFI` konumuna bağlanır; **Dosya Yöneticisi** ise yanlışlıkla silinmeyi önlemek için firmware bölümlerini (`ARTAN_EFI`, `EFI`, `ESP`, `EFI_SYSTEM`) **Gizli Dosyaları Göster** açılmadıkça `SÜRÜCÜLER` ve `/Volumes` listesinden gizler.
- **Bölüm 2 (`ARTAN_OS`, 131 MiB AFS, `0x83`):** Aktif kök dosya sistemi (`/`).
- **Bölüm 3 (`ARTAN_RECOVERY`, 64 MiB AFS, `0x27`):** Yalnızca çekirdek içinde (`kernel/src/fs/mod.rs` `RECOVERY_AFS`) bağlanır; **`/Volumes`, `list_mounts()`, Dosya Yöneticisi ve Ring 3 sistem çağrılarında asla görünmez**. Yalnızca `kernel/src/backup.rs`, Ring 0 Kurtarma Ortamı ve yönetici onaylı `backup` komutları (Ayarlar → Sistem Yedekleme ve Geri Yükleme dâhil) erişebilir.
- Dosya Yöneticisi kenar çubuğu üç ayrı kategoriye ayrılmıştır: **`KONUMLAR`** (kullanıcı klasörleri ve Çöp Kutusu), **`SÜRÜCÜLER`** (`Sistem Sürücüsü` `/` + kullanıcıya açık `/Volumes/*` diskleri) ve **`SİSTEM`** (`Sistem Uygulamaları` `/System/Apps`).

---

## 5. Desteklenen Dosya Sistemleri Özeti

Detaylı disk yerleşimi, WAL günlük kurtarma ve güvenlik modeli için [`AFS-MULTIFS-AND-SECURITY.md`](AFS-MULTIFS-AND-SECURITY.md) belgesine bakın.

| Dosya Sistemi | Modül | Erişim | Öne Çıkanlar |
| :--- | :--- | :--- | :--- |
| **`AFS`** | `kernel/src/fs/afs.rs` | **R/W (WAL)** | 4 KiB blok, CRC32 süperblok/inode, `AFSJRNL1` çökme kurtarma, extent + 128 B satır içi veri, POSIX `mode`/`uid`/`gid`, symlink |
| **`FAT12 / 16 / 32`** | `fat.rs`, `fat_vol.rs` | **R/W** (FAT16/32) | VFAT UTF-16LE LFN, ikiz FAT tablo güncellemesi, FAT32 `FSInfo`, UEFI ESP desteği |
| **`NTFS 3.x`** | `kernel/src/fs/ntfs.rs` | **R/O** | `$MFT` + USA onarımı, `$INDEX_ROOT`/`$INDEX_ALLOCATION`, resident/non-resident `$DATA`, UTF-16LE |
| **`ext4` (ext2/3)** | `kernel/src/fs/ext4.rs` | **R/W** *(metadata_csum yoksa)* | 1/2/4 KiB blok, Extent Tree (`0xF30A`) + klasik bloklar, symlink, POSIX izinleri |
| **`RamFS`** | `kernel/src/fs/ramfs.rs` | **R/W** | Bellek içi `/Data/Temp` geçici alanı |

---

## 6. Kabuk Komutları ve VFS Sistem Çağrıları

- **Kabuk (`kernel/src/shell.rs`):**
  - `mount [list | raw | <imaj_yolu> <bağlama_noktası>]` — bağlı birimleri listeler (`mount raw` Ayarlar uygulaması için `MOUNT|yol|etiket|fs|rw/ro|toplam|boş|kaynak` çıktısı verir) veya disk imajı bağlar.
  - `unmount <bağlama_noktası>` — önbelleği boşaltıp birimi güvenle ayırır.
  - `eject <bağlama_noktası | etiket | usb0>` — VFS önbelleğini ve SCSI `SYNCHRONIZE CACHE(10)` komutunu göndererek USB diski güvenle çıkarır.
  - `vault [status | init <parola> | unlock <parola> | lock | selftest]` — `/Artan/Users/<kullanici>/Vault/*` için şeffaf `ChaCha20-Poly1305` şifreli kullanıcı kasasını yönetir.
  - `mkfs afs <imaj_yolu> [kib] [etiket]`, `fsck [repair | afs <birim|imaj>]`, `sync`, `disk`
  - `ls [yol]`, `cat <yol>`, `write <yol> <metin>`, `mkdir <yol>`, `rm <yol>`, `stat <yol>`, `chmod`, `chown`, `ln -s`
- **Sistem Çağrıları (`kernel/src/arch/syscall.rs`):**
  - `SYS_READ_FILE (6)`, `SYS_WRITE_FILE (7)`, `SYS_MKDIR (9)`, `SYS_REMOVE (10)`, `SYS_SYNC (11)`
  - `SYS_FS_OP (55)` — `STAT`, atomik `RENAME`, büyük dosyalar için parçalı `READ_RANGE` / `WRITE_CHUNK` ve **Hibrit Eşzamansız Dosya İşlemleri** (`JOB_SUBMIT`, `JOB_STATUS`, `JOB_CTL`)

---

## 7. Hibrit Eşzamansız Dosya İşlemleri ve Kasa/Kurtarma Tutarlılığı

- **Çekirdek Arka Plan İşçisi (`kernel/src/fs/fileops.rs`):** `SYS_FS_OP::JOB_SUBMIT` üzerinden gönderilen kopyalama, taşıma, çöp kutusuna gönderme ve kalıcı silme işlemleri kesilebilir çekirdek işçisinde `64 KiB` dilimler hâlinde yürütülür; çoklu eşzamanlı iş kuyruğunu, `JOB_CTL` ile `Duraklat` / `Sürdür` / `İptal` / `Kapat` denetimini (`STORAGE_WRITE` veya güvenilir kabuk/dosya yöneticisi izniyle), başlangıç/bitiş masaüstü bildirimlerini ve panel halka göstergesi / yüzen iş kartları için `FOP|...` canlı telemetrisini destekler.
- **Açık VFS Hata Yayılımı:** `CreateDir`, `RemoveFile` ve `RemoveEmptyDir` adımları sessizce yutulmak yerine gerçek VFS hatalarını iş durumuna yansıtır.
- **Şifreli Kasa Sınır Güvenliği (`kernel/src/fs/mod.rs`, `vault.rs`):** `read_file_range`, `write_file_chunk` ve `rename` işlemleri aktif `/Artan/Users/<kullanıcı>/Vault/*` yollarını otomatik algılar; parçalı aktarımlarda ve kasa içi/dışı taşımalarda yola bağlı AEAD AAD ile şeffaf çözümleme ve yeniden şifreleme uygular.
- **AFS Destekli Kurtarma `fsck` (`kernel/src/recovery/mod.rs`):** Kurtarma Modu `run_fsck`, yerel AFS kökünü (`fs::is_root_afs()`) algılayarak hem `ARTAN_OS` (`fs::fsck_afs("/")`) hem de gizli `ARTAN_RECOVERY` (`fs::recovery_fsck()`) süperblok, yedek süperblok, WAL günlüğü, inode ve blok eşlemini denetler; yalnızca FAT tabanlı disklerde FAT denetimine düşer.
