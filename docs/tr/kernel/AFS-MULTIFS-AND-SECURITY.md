# Faz 20 — Çoklu Dosya Sistemi (`AFS`, `FAT32`, `NTFS`, `ext4`), Güvenlik Sertleştirme ve Sürüm `1.0.0.2701`

Bu belge, **Artan OS 1.0.0.2701** ile eklenen Artan'a özel günlüklü **`AFS` (Artan File System)** dosya sistemini, birleşik **`FAT32` / `NTFS` / `ext4`** desteğini ve **Faz 20B** bellek/yetki sertleştirmesini özetler.

---

## 1. Birleşik Blok & Bölüm Katmanı (`kernel/src/fs/block.rs`)

- **Denetleyiciden Bağımsız `BlockDevice`:** AHCI SATA, PCIe NVMe, Legacy ATA/IDE, Live ISO RAM-Disk ve VFS üzerinden bağlanan bellek içi *loopback* imajları tek arayüzden sektör ve bayt erişimi sağlar.
- **Otomatik Bölüm & İmza Tarama (`scan_all_partitions`):** Tüm fiziksel disklerde **128 girdili GPT (`EFI PART`)**, **MBR** ve ham *superfloppy* bölümleri taranarak dosya sistemi otomatik tanınır ve ikincil bölümler açılışta **`/Volumes/<etiket>`** altında otomatik bağlanır.

| Dosya Sistemi | İmza / Konum | Erişim | Öne Çıkan Özellikler |
| --- | --- | --- | --- |
| **`AFS`** (`afs.rs`) | `"ARTANFS1"` @ `0x00` | **R/W (WAL Günlüklü)** | 4 KiB blok, birincil+yedek CRC32 süperblok, WAL `AFSJRNL1` çökme kurtarma, extent + 128 B satır içi dosya/symlink, POSIX izinleri, `mkfs`/`fsck` |
| **`FAT12/16/32`** (`fat.rs`, `fat_vol.rs`) | `0x55AA` + BPB | **R/W** (FAT16/32) | VFAT UTF-16 LFN, ikiz FAT tablo güncellemesi, FAT32 `FSInfo`, UEFI ESP kök desteği |
| **`NTFS 3.x`** (`ntfs.rs`) | `"NTFS    "` @ `0x03` | **R/O (Güvenli)** | `$MFT` çoklu-run, USA sektör onarımı, `$VOLUME_NAME`, `$STANDARD_INFORMATION`, `$FILE_NAME` UTF-16LE, `$INDEX_ROOT` & `$INDEX_ALLOCATION` B-ağacı, resident/non-resident `$DATA` |
| **`ext4`** (`ext4.rs`) | `0xEF53` @ `0x438` | **R/W** (`metadata_csum` yoksa) | 1/2/4 KiB blok, 32/64-bit BGDT, **Extent Tree (`0xF30A`)** + klasik dolaylı bloklar, hızlı/blok sembolik bağlantılar, POSIX `mode`/`uid`/`gid` |

---

## 2. Artan File System (`AFS`) Disk Yapısı

```text
[ Block 0: Primary Superblock (CRC32) ]
[ Blocks 1..16: WAL Journal (AFSJRNL1 Header + 15x 4 KiB Payload Slots) ]
[ Bitmap Blocks (1 bit / 4 KiB block) ]
[ Inode Table (256 B/inode, per-inode CRC32, 8 direct extents or 128 B inline data) ]
[ Data Region (4 KiB blocks, UTF-8 8-byte-aligned directory records) ]
[ Last Block: Backup Superblock (CRC32) ]
```

- **WAL Çökme Kurtarma:** Her üst veri değişikliği önce günlük slotlarına ve `COMMITTED` + CRC32 başlığıyla diske yazılır, ardından donanım `flush()` sonrası hedef bloklara aktarılır. Yarım kalan yazmalar açılışta güvenle atılır; onaylanmış işlemler otomatik olarak tekrarlanır (*replay*).
- **Birincil Sistem Diski (`256 MiB` 3 Bölümlü Hibrit UEFI + Yerel AFS + Gizli Kurtarma):** `scripts/lib/afs_disk.py` tarafından oluşturulan `build/artan-disk.img`, `60 MiB` UEFI ESP (`ARTAN_EFI`), `131 MiB` yerel günlüklü **AFS** kök birimi (`ARTAN_OS`) ve yalnızca Ring 0 içinde bağlanan (`RECOVERY_AFS`) **`64 MiB` gizli AFS Kurtarma bölümünü (`ARTAN_RECOVERY`, MBR `0x27`)** birleştirir.
- **Büyük Dosya & Yeniden Adlandırma Sistem Çağrısı (`SYS_FS_OP = 55`):** `STAT`, `RENAME`, `READ_RANGE` ve `WRITE_CHUNK` alt işlemleriyle büyük dosyalar donma yaşanmadan parçalı okunup yazılır ve Masaüstü/Dosya Yöneticisi `F2` yerinde yeniden adlandırması atomik olarak gerçekleştirilir.
- **İsteğe Bağlı Açılış ve `selftest` Öz-Testi:** `afs::self_test()`, `vault::self_test()`, `crypto::run_self_tests()` ve `script::self_test()` hızlı açılış için varsayılan olarak ertelenmiştir (açılışta `/Data/System/boot_selftest.cfg` ile etkinleştirilebilir) ve terminalden `selftest` komutuyla anında çalıştırılabilir.

---

## 3. Uygulama Yetkileri ve Bellek Sertleştirme (Faz 20B)

- **`.artapp` Yetki Modeli (`AppCapabilities`):** Her uygulama yalnızca kendi `/Data/Apps/{app.id}`, `/Data/Logs/{app.id}` ve `/Data/Temp` kum havuzuna yazabilir; kullanıcı diskinden okuma (`storage.read`), yazma (`storage.write`), ağ (`network`), ses (`audio`), ekran kaydı (`capture`), kamera (`camera`, `AppCapabilities::CAMERA = 1 << 15`), masaüstü (`desktop`, yalnızca `/Artan/Users/<aktif_kullanıcı>/Desktop` ile sınırlı), süreç denetimi (`process.spawn`/`kill`) ve kabuk (`shell.exec`) manifest izinlerine göre `kernel/src/arch/syscall/` içinde zorunlu kılınır. Tüm VFS güvenlik denetimleri `..`/`//` yol atlatmalarını engellemek için `fs::normalize_rel_path` kullanır.
- **Çekirdek Dışı İmzalama Anahtarları (`crypto/pkg_sign.rs`):** Resmî Ed25519 özel imzalama tohumu (`ARTAN_DEV_SEED`) çekirdek ikilisinden tamamen kaldırılmıştır; çekirdek yalnızca açık doğrulama anahtarını taşır.
- **Ring 3 ASLR:** CSPRNG (`crypto::rng`) ile her yeni süreçte kullanıcı yığını (`16 MiB` pencere), heap (`64 MiB` pencere) ve SHM (`64 MiB` pencere) taban adresleri rastgeleleştirilir.
- **Donanımsal Yığın Koruma Sayfaları (Guard Pages):** Hem Ring 3 kullanıcı yığınlarının hem `0xFFFF_FFFF_B000_0000` çekirdek yığını havuzunun tabanında eşlenmemiş 4 KiB koruma sayfası bırakılır.
- **Katı `W^X` Politikası:** `elf_loader.rs` ve `vmm::map_user_page_in` aynı anda hem yazılabilir hem çalıştırılabilir (`W+X`) sayfa eşlemelerini reddeder.

---

## 4. Faz 25A — Donanım Güvenlik Sertleştirme, Çalışma Zamanı İzinleri ve Şifreli AFS Kasası

- **`CR4.SMEP`, `CR4.SMAP` ve `FSGSBASE`:** Tüm çekirdeklerde Supervisor Mode Execution/Access Prevention etkinleştirilir (doğrulanmış kullanıcı belleği erişimleri için kapsamlı `UserAccessGuard` `stac`/`clac` pencereleriyle) ve çekirdek başına durum için `FSGSBASE` + `IA32_KERNEL_GS_BASE` kullanılır.
- **Etkileşimli Çalışma Zamanı İzinleri ve `AdminAuthMode`:** Hassas yetki isteyen çağrılar `Layer 5` güvenlik onayı açar ve kararları `/Data/System/permissions.cfg` dosyasına kaydeder (`perm` komutu). Tüm yönetici yükseltme diyalogları sistem geneli **`AdminAuthMode`** (`Parola` / `Yalnızca Onay`, `uac` komutu / Ayarlar -> Kullanıcılar -> Yönetici Ayarları) ayarını uygular.
- **Şifreli AFS Kullanıcı Kasası (`kernel/src/fs/vault.rs`):** `/Artan/Users/<kullanıcı>/Vault/*` için isteğe bağlı şeffaf `PBKDF2-HMAC-SHA256` + `ChaCha20-Poly1305` kimlik doğrulamalı şifreleme (`vault [status|init|unlock|lock|selftest]`); oturum kilidinde veya çıkışta kasa anahtarlarını bellekten otomatik sıfırlar. `init_vault` mevcut `.vault.meta` dosyasının üzerine yazılmasını engeller; VFS `read_file_range` / `write_file_chunk` / `rename` işlemleri parçalı aktarım ve taşımalarda yola bağlı AEAD bütünlüğünü korur.
- **Tuzlanmış `PBKDF2-HMAC-SHA256` Kullanıcı Parolaları ve Görev Bazlı Yetki Koruması (`kernel/src/security.rs`, `kernel/src/task/mod.rs`):** `/Data/System/users.cfg` içindeki kullanıcı parolaları 16 bayt CSPRNG tuzu ve `PBKDF2-HMAC-SHA256` (`4096` yineleme, `pbkdf2$<tuz>$<özet>`) ile sabit zamanlı doğrulamayla (`sha256::ct_eq`) saklanır; eski özetler giriş/yükseltme sırasında otomatik yükseltilir. Çekirdek içi `with_system_write` çağrıları derinlik sayacını görev TCB üzerinde (`Task::system_write_depth`, kilitsiz `ACTIVE_SYSTEM_WRITERS` hızlı yolu ile) tutarak kesme ve SMP çekirdek göçünde yetki sızıntısını önler.
- **Sistem Çağrısı ve Kabuk Sertleştirmesi (`kernel/src/arch/syscall/`, `kernel/src/shell/`):**
  - Yetkisiz Ring 3 süreçlerinin `SYS_READ_FILE` ve `SYS_FS_OP::READ_RANGE` ile `/Data/System/users.cfg`, `/Data/System/vault*` ve `/Artan/Users/*/.vault.meta` dosyalarını okuması engellenir ve `SYS_READ_FILE`, `SYS_LIST_DIR`, `SYS_FS_OP` çağrılarında `AppCapabilities::STORAGE_READ` zorunlu kılınır.
  - `arch/syscall/fs.rs` ve `proc.rs` sıkı SMAP kapsamlı `user_mem` yardımcıları kullanarak VFS/disk I/O, ELF yükleme ve kabuk yürütme boyunca donanımsal SMAP'ı (`AC = 0`) etkin tutar.
  - `SYS_SYS_CONFIG`, `location::is_app_allowed` izni olmayan uygulamalar için GPS koordinatlarını (`location_lat`/`lon`/`alt`/`preset`) gizler.
  - `SYS_INSTALL_APP` için `AppCapabilities::STORAGE_APPS`, `SYS_FS_OP::JOB_CTL` için güvenilir kabuk/dosya yöneticisi kimliği veya `STORAGE_WRITE` zorunludur; `SYS_CAMERA_OP` çift izin istemini önlemek için mevcut `CAMERA`/`VIDEO_CAPTURE` yetkilerini tek denetimde kontrol eder.
  - Kabukta `perm grant|revoke|reset` komutları yönetici yetkisi (`can_write_system()`) gerektirir ve `[SHELL] >` seri port günlüğü `passwd`, `useradd`, `login`, `sudo`, `vault init|unlock|passwd|rekey` parolalarını `[REDACTED]` olarak maskeler.

---

## 5. Kabuk Komutları ve Sürüm `1.0.0.2701` (Faz 20C)

- `mount [list | <imaj> <bağlama_noktası>]` / `unmount <bağlama_noktası>` / `eject <bağlama|etiket|usb0>`
- `mkfs afs <imaj_yolu> [kib] [etiket]` / `fsck [repair | afs <birim|imaj>]`
- `stat <yol>`, `chmod <sekizli> <yol>`, `chown <kullanıcı> <yol>`, `ln -s <hedef> <bağlantı>`
- `secinfo`, `caps [pid]`, `perm [list|reset]`, `uac [password|confirm]`, `vault [status|init|unlock|lock|selftest]`, `backup [status|list|create|restore|delete|factory-reset|repair|cancel]`, `ver` / `uname`
- Tüm çekirdek, `shared`, dil paketleri, 12 `.artdrv` sürücüsü ve **21 yerleşik `.artapp` paketi** (18 GUI + 3 CLI) sürüm **`1.0.0.2701`** olarak standartlaştırılmıştır.
