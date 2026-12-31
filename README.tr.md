# Artan OS (`1.0.0.2701`)

**Dil:** [English](README.md) · **Türkçe**  
**Hızlı Bağlantılar:** [Sistem Gereksinimleri](docs/tr/REQUIREMENTS.md) · [Derleme ve VM Rehberi](docs/tr/build/BUILD-GUIDE.md) · [Yol Haritası](docs/tr/ROADMAP.md) · [Belge Dizini](docs/README.md) · [Lisans](LICENSE)

![Mimari](https://img.shields.io/badge/Mimari-x86__64%20UEFI-2563eb)
![Rust](https://img.shields.io/badge/Dil-Rust%20%23!%5Bno__std%5D%20%2B%20ASM-ea580c)
![Bağımlılık](https://img.shields.io/badge/D%C4%B1%C5%9F%20Crate-0-16a34a)
![Lisans](https://img.shields.io/badge/Lisans-MIT-64748b)

**Artan OS**, sıfırdan saf **`#![no_std]` Rust** ve satır içi **`x86_64` Assembly** ile geliştirilen, **sıfır dış bağımlılıklı**, çekirdek ve arayüz katmanında **sıfır kayan nokta (float)** kullanan, **hibrit Ring 3 buzlu cam masaüstü ortamına** sahip 64-bit bir **UEFI işletim sistemidir**.

---

## Genel Bakış ve Tasarım Felsefesi

Artan OS, üretici yazılımından (UEFI) günlük masaüstü uygulamalarına kadar tüm yığını kendi içinde barındırır:

- **Sıfır Dış Bağımlılık:** Hiçbir `crates.io` paketi, `pip` kütüphanesi veya harici ISO/FAT aracı (`xorriso`, `oscdimg`, `mkisofs`) gerektirmez. Proje tamamen çevrimdışı derlenir.
- **Çökme Yalıtımlı Hibrit Mimari:** Temel önyükleme, bellek, VFS, zamanlama ve kurtarma bileşenleri Ring 0 çekirdeğinde (`kernel/`) çalışırken; **uygulamalar (`.artapp`)**, **aygıt sürücüleri (`.artdrv`)**, **masaüstü çalışma yüzeyi (`desktop.artapp`)** ve **panel/dock/başlatıcı (`shell.artapp`)** `[SVC]` korumalı ve Watchdog destekli yalıtılmış Ring 3 süreçlerinde çalışır.
- **Tek Kaynaklı UI Çerçevesi (`artan-ui`):** Hem Ring 0 sistem yüzeyleri (Kilit Ekranı, Diyaloglar, `Alt+Tab` Geçişi, Dock Önizleme, Yaslama Menüsü) hem de Ring 3 `.artapp` uygulamaları aynı `artan-ui` bileşen kitini paylaşarak tutarlı görünüm, bulanıklık ve animasyon sunar.
- **Temiz Çift Dilli Yapı:** Çekirdek kod, günlükler ve belge dosya adları İngilizce tutulur; arayüz çevirileri `.artloc` dil paketlerinde (`en-US`, `tr-TR`) saklanır.

---

## Öne Çıkan Özellikler

### Çekirdek, SMP ve Güvenlik
- **Özel UEFI Önyükleyici (`artan-boot`):** GOP doğrusal çerçeve arabelleği, ACPI `RSDP` v1.0/v2.0 algılama, 4 seviyeli sayfalama (`HHDM` + üst-yarı ELF64) ve **El Torito UEFI Live ISO** RAM diski önyükleme destekli saf Rust `x86_64-unknown-uefi` bootloader.
- **Çok Çekirdekli SMP ve Donanım Zamanlayıcıları:** ACPI `MADT` çözümleme, Local APIC / x2APIC, I/O APIC, HPET nanosaniye zamanlayıcısı ve **`MAX_CPUS = 16`** çekirdeğe kadar gerçek `INIT-SIPI-SIPI` SMP desteği.
- **Bellek ve Yalıtım:** 4 KiB bitmap fiziksel çerçeve yöneticisi, dinamik çekirdek yığını (`1 MiB → 128 MiB`), `W^X`, donanım `NX/XD`, 4 KiB yığın koruma sayfaları, ASLR, paylaşımlı bellek IPC ve **`SYS_DIALOG = 53`**, **`SYS_INPUT_POLL = 54`**, **`SYS_FS_OP = 55`**, **`SYS_CAMERA_OP = 56`**, **`SYS_LOCATION_OP = 57`**, **`SYS_WIN_PRESENT_RECT = 58`**, **`SYS_CAPTURE_CTL (SET_CONFIG)`** ile çok kanallı **`SYS_AUDIO_OP = 47`** dâhil **57 tanımlı sistem çağrısı**.
- **Kurtarma ve Güvenlik:** Çoklu kullanıcı oturum yönetimi, **Yönetici Olarak Çalıştır (UAC)** parola doğrulama, Güvenli Mod (`F8`), Kurtarma Ortamı (`F9`), animasyonlu Önyükleme/Hoş Geldiniz/Güç ekranları ve `/Data/Logs/System/` çökme günlüğü kaydı.

### Depolama, Ağ ve Kriptografi
- **Çoklu Dosya Sistemli VFS:** Birincil **`192 MiB` Hibrit UEFI + Yerel Günlüklü AFS** disk imajı (WAL oynatma, CRC32, extent, POSIX izinleri, `mkfs`/`fsck`, parçalı `SYS_FS_OP`), okuma/yazma **FAT12/16/32** (VFAT LFN), okuma/yazma **ext4**, salt okunur **NTFS 3.x**, geçici **RamFS** ve kullanıcı bazlı `.Trash`.
- **Depolama Denetleyicileri:** AHCI SATA (LBA48), PCIe NVMe ve Legacy ATA/IDE (`/Volumes/<etiket>` otomatik bağlama).
- **TCP/IP ve Saf Rust Kriptografi:** IPv4, ARP, ICMP, DHCP, DNS, durumlu TCP, SNTP, SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS** ve **Ed25519** paket/sürücü imzalama.

### Artan UI ve Hibrit Masaüstü Kabuğu
- **Buzlu Cam Masaüstü:** Paneller, Pencereler ve Başlatıcı için ayrı bulanıklık/saydamlık ayarları; Açık/Koyu temalar ve canlı özel Vurgu Renkleri (`ColorPicker`); Güç Tasarrufu modunda ağır görsel efektlerin otomatik kapatılması.
- **Hibrit Ring 3 Kabuk (`desktop.artapp` + `shell.artapp`):** Üst/Alt/Çift panel modları, sürükleyip sıralanabilir ve çoklu pencere gruplamalı Dockbar, 2 modlu Başlatıcı (Panel ve Tam Ekran, Izgara/A-Z Liste), **her yerde `38px` kenarlıklı SVG Bağlam Menüleri** (Ring 3 basamaklı alt menüler ve SDK bağlam menüsü eklenti kaydı `libartan::ctx_menu`), **Katman 5 `Fn+` Ses/Parlaklık OSD**, pencere/panel **Tooltip** ipuçları, **Panel Sistem Tepsisi API'si**, **`F2` yerinde yeniden adlandırma & uygulamalar arası DnD**, durum kapsülünde canlı Kulaklık/Mikrofon/Kamera/Konum gizlilik simgeleri ve özelleştirilebilir **Hızlı Ayarlar** (1/2/3 sütun, `Wi-Fi`, `Bluetooth`, `Konum`, `Ekran`, `Güç` ve **`Ses & Mikser`** alt menüleri).
- **Birleşik `artan-ui` Bileşen Kiti (39 Bileşen Modülü):** `Breadcrumb`, `Button`, `Card`, `Checkbox`, `ColorPicker`, `ContextMenu`, `Dialog`, `GridView`, `ImageView`, `Label`, `Layout`, `ListView`, `ModalDialog`, `NumberInput`, `OptionList`, `OptionRow`, `OsdOverlay`, `ProgressBar`, `RadioButton`, `ScrollView`, `SegmentedControl`, `SelectBox`, `Sidebar` (`Card` & `Dock`), `Slider`, `SnapFlyout` (standart + CSD), `Spinner`, `SplitPane`, `StackedBar`, `SubPage`, `TabBar`, `TableView`, `TabStrip`, `TextBox`, `TextInput`, `TextView`, `Tile`, `Toast`, `ToggleSwitch`, `Tooltip`.
- **Tipografi, Simgeler ve Medya:** 5 ağırlıklı **Artan Sans** TrueType varsayılan yazı tipi (tam Türkçe UTF-8), **105 semantik `IconId`** (`IconId::Rename` + geliştirilmiş `edit.png`/`rename.png` dâhil) + tema uyumlu `draw_outline_icon` + **240** Artan Vektör Paketi PNG simgesi, premultiplied-alpha ölçekleme, **PNG/JPEG/BMP/GIF/WebP** desteği, özel kayıt klasörlü **PNG/JPEG/BMP** ekran görüntüsü ve **RIFF AVI / Ham MJPEG** ekran kaydı (`capture_cmd::SET_CONFIG`), gerçek sabit noktalı **`MP3` Layer III & `Ogg Vorbis I`** ses oynatma, **8 kanallı uygulama bazlı PCM mikseri**, **Intel HDA kulaklık/mikrofon jak algılama & Input Stream 0 DMA mikrofon yakalama**, canlı **Kamera (`camera_uvc.artdrv` + `camera.artapp`)**, **F11 Tam Ekran** ve **Oyun Girdi Temeli** (`SYS_INPUT_POLL` + Fare Kilidi).

---

## Yerleşik Uygulamalar ve Modüler Sürücüler

### Ring 3 `.artapp` Uygulamaları (20 paket: 19 Sistem + 1 Çökme Testi, ayrıca `.artsc` CLI betikleri)
| Kategori | Uygulamalar |
| :--- | :--- |
| **Kabuk ve Sistem Hizmetleri** | `desktop.artapp` (Katman 1 masaüstü, `F2` adlandırma, DnD), `shell.artapp` (Panel, Dock, Başlatıcı, Eşzamansız Dosya İlerleme ve Hızlı Ayarlar Mikser), `installer.artapp` (Paket Kurucu), `store.artapp` (GitHub Pages/Releases Uygulama Mağazası ve Geliştirici Stüdyosu; çevrimdışı ekranı ve pencereyi kilitlemeyen Yeniden Dene desteği) |
| **Sistem Yönetimi** | `settings.artapp` (Sistem Ayarları: kaydırılabilir Ana Sayfa, `SubPage`, `OptionList`, OTA Güncelleme, Kurtarma Yedekleme ve Ses Mikseri), `monitor.artapp` (Sistem İzleyici: Disk % sütunu, Yeni İşlem Başlat, `[SVC]` Yönetimi ve kategorize Ayarlar), `devices.artapp` (Donanım ve `.artdrv` Yöneticisi), `terminal.artapp` (Boru `\|`, `>`, `>>`, Tab tamamlama, geçmiş ve sol menülü Ayarlar) |
| **Üretkenlik** | `filemanager.artapp` (Çok sekmeli, `Breadcrumb`, Marquee seçim, `F2` adlandırma, DnD, Çöp Kutusu ve kategorize Ayarlar), `notepad.artapp` (Zengin biçimlendirme çubuğu, Markdown önizleme ve kategorize Ayarlar), `calculator.artapp` (Standart/Gelişmiş bilimsel kip ve tam ekran tıklanabilir Geçmiş), `clock.artapp` (Sidebar menülü ana arayüz ve kategorize Ayarlar), `archive.artapp` (ZIP/DEFLATE, TAR, ISO, RAR, şifreli arşivler, bağlam menüsü eklentileri ve alt köşe ilerleme) |
| **Medya ve Yakalama** | `capture.artapp` (3 Kipli Fotoğraf PNG/JPG/BMP, Ekran Videosu AVI/MJPEG + Mikrofon, Sesli Mikrofon WAV + format ve kayıt klasörü seçimi sunan özel Ayarlar penceresi), `camera.artapp` (Stüdyo Vizör, Sığdır/Doldur ölçekleme, kompozisyon kılavuzları, canlı filtre çubuğu ve Ayarlar), `photos.artapp`, `video.artapp`, `media.artapp` (WAV/FLAC/MP3/Ogg Vorbis) |
| **Rehber ve Tanılama** | `uikit.artapp` (`apps/artan_guide` — Artan Rehber ve UI Stüdyosu), `crashtest.artapp` (`/Artan/Apps/` altında çökme yalıtım testi; `sysinfo` ve `listdir` `/System/Scripts/*.artsc` altındadır) |

### Ring 3 `.artdrv` Sürücüleri (12 paket: 11 Sistem + 1 3. Parti)
- **Sistem Sürücüleri (`/System/Drivers/`):** `display_modeset.artdrv`, `gpu.artdrv`, `audio_hda.artdrv` *(HDA jak algılama + Input Stream 0 mikrofon DMA)*, `camera_uvc.artdrv` *(`drv_class::CAMERA = 12`)*, `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv`, `usb_xhci.artdrv`, `battery.artdrv`, `bluetooth.artdrv`, `sys_telemetry.artdrv` *(+ gömülü `telemetry.fw`)*
- **3. Parti Örnek (`/Artan/Drivers/`):** `sample_vendor_gpu.artdrv` (yetkisiz I/O engellemesini gösteren korumalı örnek sürücü)

---

## Hızlı Başlangıç (Derleme ve Çalıştırma)

Gereksinimler: **Rust `stable`** (`rustup`, kök dizindeki [`rust-toolchain.toml`](rust-toolchain.toml) dosyasını otomatik okur) ve isteğe bağlı **QEMU + OVMF**. Detaylar için [Sistem Gereksinimleri](docs/tr/REQUIREMENTS.md) ve [Derleme ve VM Rehberi](docs/tr/build/BUILD-GUIDE.md) belgelerine bakın.

```powershell
# PowerShell (Windows) — Release + UEFI Live ISO derle
.\scripts\build.ps1 -Release -Iso

# Derle ve kalıcı SATA disk imajını QEMU'da başlat (Windows'ta varsayılan: -display sdl)
.\scripts\build.ps1 -Release -Run

# Yeniden derlemeden mevcut Live ISO imajını QEMU'da aç
.\scripts\build.ps1 -BootOnly -Iso
```

```bash
# Python 3 (Windows / Linux / macOS)
python3 scripts/build.py --release --iso
python3 scripts/build.py --release --run
python3 scripts/build.py --boot-only --iso
```

```bat
:: Windows CMD
scripts\build.bat --release --iso
scripts\build.bat --release --run
```

```sh
# POSIX sh / Bash (Linux / macOS / WSL / Git Bash)
./scripts/build.sh --release --iso
./scripts/build.sh --release --run
```

> **İpucu:** QEMU'da `-device usb-tablet` etkinken fare **yakalamasız (seamless)** çalışır. Göreli fare modunda yakalamayı açıp kapatmak için **`Ctrl + Alt + G`** kısayolunu kullanabilirsiniz.

---

## Depo Yapısı

```text
Artan OS Core/
├── .github/      # GitHub Actions iş akışları (Mağaza PR doğrulama & Pages/OTA yayını)
├── boot/         # Özel 64-bit UEFI önyükleyici (artan-boot)
├── kernel/       # Üst-yarı #![no_std] x86_64 çekirdek, VFS, SMP, TCP/TLS, bileşimleyici
├── shared/       # Sıfır-alloc ABI tipleri, sistem çağrısı kimlikleri, .artapp/.artdrv/.artupd
├── artan-ui/     # Ring 0 ve Ring 3 arasında paylaşılan 39 modüllü UI bileşen kiti
├── sdk/          # libartan (ctx_menu dâhil), libartan-ui ve libartan-drv SDK crate'leri
├── apps/         # 20 bağımsız Ring 3 uygulama crate'i (19 Sistem + crashtest)
├── drivers/      # 12 bağımsız Ring 3 .artdrv sürücü crate'i (11 Sistem + 1 3. Parti)
├── store/        # GitHub Pages / Releases Mağaza kataloğu (apps.json, developers.json) & OTA kanalları
├── assets/       # Artan Sans/OFL yazı tipleri, 240 vektör simge, duvar kağıtları, .artloc
├── scripts/      # Derleyici ve araçlar (build.py/.ps1/.sh/.bat, build-app.*, build-update.py, build-github-repo.py, new-app.py)
├── tools/        # Yerel artapp-pack paketleyici aracı
├── docs/         # Çift dilli belgeler (en/ ve tr/ altında birebir aynı İngilizce dosya adları)
├── REQUIREMENTS.md
├── README.md
├── README.tr.md
└── LICENSE
```

---

## Belgeler ve Yol Haritası

Tüm kategorilere ayrılmış belgeler için [`docs/README.md`](docs/README.md) dizinine bakın:

- **Gereksinimler ve Derleme:** [Sistem Gereksinimleri](docs/tr/REQUIREMENTS.md) · [Derleme ve VM Rehberi](docs/tr/build/BUILD-GUIDE.md) · [Yol Haritası](docs/tr/ROADMAP.md)
- **Çekirdek ve Sürücüler:** [Mimari](docs/tr/kernel/ARCHITECTURE.md) · [SMP ve Donanım](docs/tr/kernel/SMP-HARDWARE-AND-DRIVERS.md) · [AFS ve Çoklu FS](docs/tr/kernel/AFS-MULTIFS-AND-SECURITY.md) · [`.artdrv` Mimarisi](docs/tr/kernel/DRIVER-ARCHITECTURE-ARTDRV.md)
- **Artan UI ve Masaüstü:** [Hibrit Masaüstü Kabuğu](docs/tr/artan-ui/HYBRID-DESKTOP-SHELL.md) · [Artan UI Bileşen Kiti](docs/tr/artan-ui/ARTAN-UI-TOOLKIT.md) · [Simgeler ve Diyaloglar](docs/tr/artan-ui/ICONS-DIALOGS-AND-SECURITY.md)
- **SDK ve Paketleme:** [Uygulama SDK Rehberi](docs/tr/sdk/APP-SDK-GUIDE.md) · [Sürücü SDK Rehberi](docs/tr/sdk/DRIVER-SDK-GUIDE.md) · [`.artapp` Biçimi](docs/tr/development/ARTAPP-FORMAT.md)

---

## Lisans ve Üçüncü Taraf Varlıklar

- **Kaynak Kod:** **MIT Lisansı** kapsamındadır — bkz. [`LICENSE`](LICENSE).
- **Marka Varlıkları:** `assets/Images/logo.png` ve `assets/Images/artan-icon.png` Artan OS projesine ait tescilli görsellerdir (Tüm Hakları Saklıdır).
- **Yazı Tipleri ve Duvar Kağıtları:** Gömülü `.ttf` yazı tipleri **SIL Open Font License 1.1** (`assets/Fonts/OFL.txt`), duvar kağıtları ise **Unsplash Lisansı** kapsamındadır. Tam atıflar için [`docs/LICENSES.md`](docs/LICENSES.md) dosyasına bakın.
