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
- **Bellek ve Yalıtım:** 4 KiB bitmap fiziksel çerçeve yöneticisi, dinamik çekirdek yığını (`1 MiB → 128 MiB`), `W^X`, donanım `NX/XD`, 4 KiB yığın koruma sayfaları, ASLR, paylaşımlı bellek IPC ve **`SYS_DIALOG = 53`** ile **`SYS_INPUT_POLL = 54`** dahil **53 tanımlı sistem çağrısı**.
- **Kurtarma ve Güvenlik:** Çoklu kullanıcı oturum yönetimi, **Yönetici Olarak Çalıştır (UAC)** parola doğrulama, Güvenli Mod (`F8`), Kurtarma Ortamı (`F9`), animasyonlu Önyükleme/Hoş Geldiniz/Güç ekranları ve `/Data/Logs/System/` çökme günlüğü kaydı.

### Depolama, Ağ ve Kriptografi
- **Çoklu Dosya Sistemli VFS:** Günlüklü yerel **AFS v1** (WAL oynatma, CRC32, extent, POSIX izinleri, `mkfs`/`fsck`), okuma/yazma **FAT12/16/32** (VFAT LFN), okuma/yazma **ext4**, salt okunur **NTFS 3.x**, geçici **RamFS** ve kullanıcı bazlı `.Trash`.
- **Depolama Denetleyicileri:** AHCI SATA (LBA48), PCIe NVMe ve Legacy ATA/IDE (`/Volumes/<etiket>` otomatik bağlama).
- **TCP/IP ve Saf Rust Kriptografi:** IPv4, ARP, ICMP, DHCP, DNS, durumlu TCP, SNTP, SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS** ve **Ed25519** paket/sürücü imzalama.

### Artan UI ve Hibrit Masaüstü Kabuğu
- **Buzlu Cam Masaüstü:** Paneller, Pencereler ve Başlatıcı için ayrı bulanıklık/saydamlık ayarları; Açık/Koyu temalar ve canlı özel Vurgu Renkleri (`ColorPicker`); Güç Tasarrufu modunda ağır görsel efektlerin otomatik kapatılması.
- **Hibrit Ring 3 Kabuk (`desktop.artapp` + `shell.artapp`):** Üst/Alt/Çift panel modları, Yüzen/İçerik/Tam genişlik ve sürükleyip sıralanabilir Dockbar, çoklu pencere gruplama, 2 modlu Başlatıcı (Panel ve Tam Ekran, Izgara/Liste, simge boyutları), **her yerde 44px Bağlam Menüleri**, **Panel Sistem Tepsisi API'si** ve satır içi alt menülü (`Wi-Fi`, `Bluetooth`, `Güç`) / uzun basmalı tepkili **Hızlı Ayarlar** kapsülü.
- **Birleşik `artan-ui` Bileşen Kiti (25+ Bileşen):** `Button`, `Tile`, `OptionRow`, `GridView`, `ListView`, `TableView`, `Slider`, `ColorPicker`, `ToggleSwitch`, `SegmentedControl`, `TabBar`, `Sidebar`, `ScrollView`, `ProgressBar`, `TextBox`, `TextInput`, `TextView`, `Label`, `Card`, `ImageView`, `ContextMenu`, `ModalDialog`, `SnapFlyout`, `Toast`.
- **Tipografi, Simgeler ve Medya:** 5 ağırlıklı **Artan Sans** TrueType varsayılan yazı tipi (tam Türkçe UTF-8), **231** Artan Vektör Paketi simgesi, premultiplied-alpha ölçekleme, **PNG/JPEG/BMP/GIF/WebP** desteği, **RIFF AVI MJPEG** video kayıt/oynatma, donmasız arka plan sıkıştırılmış PNG ekran görüntüleri, **F11 Tam Ekran** ve **Oyun Girdi Temeli** (`SYS_INPUT_POLL` + Fare Kilidi).

---

## Yerleşik Uygulamalar ve Modüler Sürücüler

### Ring 3 `.artapp` Uygulamaları (20 paket)
| Kategori | Uygulamalar |
| :--- | :--- |
| **Kabuk ve Sistem Hizmetleri** | `desktop.artapp` (Katman 1 masaüstü), `shell.artapp` (Panel, Dock, Başlatıcı ve açılır pencereler), `installer.artapp` (Paket Kurucu) |
| **Sistem Yönetimi** | `settings.artapp` (Ayarlar 2.0), `monitor.artapp` (Sistem İzleyici ve `[SVC]` Yönetimi), `devices.artapp` (Donanım Yöneticisi), `terminal.artapp` (Boru `\|`, `>`, `>>`, Tab tamamlama, geçmiş) |
| **Üretkenlik** | `filemanager.artapp` (Arama, `GridView` küçük resimler, Çöp Kutusu), `notepad.artapp`, `calculator.artapp`, `clock.artapp`, `archive.artapp` |
| **Medya ve Yakalama** | `capture.artapp` (Ekran Görüntüsü ve Video Kayıt), `photos.artapp`, `video.artapp`, `media.artapp` |
| **UI Vitrini ve CLI Araçları** | `uikit.artapp`, `sysinfo.artapp`, `listdir.artapp`, `crashtest.artapp` (`/Artan/Apps/` altında çökme yalıtım testi) |

### Ring 3 `.artdrv` Sürücüleri (11 paket)
- **Sistem Sürücüleri (`/System/Drivers/`):** `display_modeset.artdrv`, `gpu.artdrv`, `audio_hda.artdrv`, `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv`, `usb_xhci.artdrv`, `battery.artdrv`, `bluetooth.artdrv`, `sys_telemetry.artdrv` *(+ gömülü `telemetry.fw`)*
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
├── boot/         # Özel 64-bit UEFI önyükleyici (artan-boot)
├── kernel/       # Üst-yarı #![no_std] x86_64 çekirdek, VFS, SMP, TCP/TLS, bileşimleyici
├── shared/       # Sıfır-alloc ABI tipleri, sistem çağrısı kimlikleri, .artapp / .artdrv
├── artan-ui/     # Ring 0 ve Ring 3 arasında paylaşılan tek kaynaklı UI bileşen kiti
├── sdk/          # libartan, libartan-ui ve libartan-drv geliştirici SDK crate'leri
├── apps/         # 18 bağımsız Ring 3 uygulama crate'i (20 .artapp paketi)
├── drivers/      # 11 bağımsız Ring 3 .artdrv sürücü crate'i
├── assets/       # Artan Sans/OFL yazı tipleri, 231 vektör simge, duvar kağıtları, .artloc
├── scripts/      # Çapraz platform derleyiciler (build.py, .ps1, .sh, .bat, build-app.*)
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
