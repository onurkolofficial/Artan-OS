# Artan OS — Sistem Gereksinimleri (`1.0.0.2701`)

**Dil:** [English](../../REQUIREMENTS.md) · **Türkçe**  
**İlgili Belgeler:** [README](../../README.tr.md) · [Derleme ve VM Rehberi](build/BUILD-GUIDE.md) · [Yol Haritası](ROADMAP.md) · [Belge Dizini](../README.md)

Bu belge, **Artan OS** (`1.0.0.2701`) işletim sistemini çalıştırmak ve kaynak koddan derlemek için gereken en düşük (desteklenen taban) ve önerilen donanım, üretici yazılımı, sanallaştırma ve geliştirme ortamı gereksinimlerini listeler.

---

## 1. En Düşük ve Önerilen Sistem Gereksinimleri

| Bileşen | En Düşük (Desteklenen Taban) | Önerilen |
| :--- | :--- | :--- |
| **Mimari ve İşlemci (CPU)** | 64-bit `x86_64` (`AMD64` / `Intel 64`), **1 mantıksal çekirdek**, Long Mode, 4 seviyeli sayfalama, `SYSCALL`/`SYSRET`, `SSE2` | **2–6 mantıksal çekirdek** (gerçek SMP `INIT-SIPI-SIPI` ile **`MAX_CPUS = 16`** çekirdeğe kadar destek), donanım `NX/XD` (`EFER.NXE`), Local APIC / x2APIC, I/O APIC, HPET, `RDRAND` |
| **Üretici Yazılımı (Firmware)** | **64-bit UEFI (`x86_64`)**, **UEFI GOP** 32bpp doğrusal çerçeve arabelleği ve ACPI `RSDP` (v1.0 veya v2.0) | ACPI 2.0 `XSDT`/`MADT`/`HPET` tablolarını sunan modern UEFI (sanal makinelerde `OVMF` / EDK2) |
| **Bellek (RAM)** | **`256 MiB`** (kalıcı SATA disk ile `1024×768` / `1280×720` temel oturum)<br>**`512 MiB`** pratik alt sınır (özellikle UEFI Live ISO için) | **`2 GiB – 4 GiB`** (`1600×900` / `1920×1080` buzlu cam bileşimleme, medya çözme ve ekran kaydı için derleme betiklerinde varsayılan `4G`) |
| **Ekran / GPU** | **`1024×768`**, 32bpp (`BGRX8888` / `RGBX8888`) UEFI GOP | `display_modeset.artdrv` ile **`1280×720`, `1600×900` veya `1920×1080` @ 60 Hz** (Bochs VBE/BGA `0x01CE`/`0x01CF` veya VMware SVGA II `15AD:0405`) |
| **Depolama** | **`64 MiB`** kalıcı SATA disk imajı (`build/artan-disk.img`) **veya** **`~31 MiB`** UEFI Live ISO (`build/artan-os.iso`, sabit disk gerektirmez) | AHCI SATA denetleyici (`64 MiB+` kalıcı disk), PCIe NVMe veya Legacy ATA/IDE |
| **Girdi Aygıtları** | Klasik **8042 PS/2 klavye (`IRQ1`)** ve **PS/2 fare (`IRQ12`)** (IntelliMouse 4 baytlık tekerlek destekli) | `usb_xhci.artdrv` üzerinden **USB 3.x xHCI (`PCI 0C:03:30`)**, USB HID Klavye, Fare veya **Yakalamasız Mutlak USB Tablet** (PS/2, Ring 0 yedek yolu olarak her zaman etkin kalır) |
| **Ses** *(isteğe bağlı)* | Açılış için zorunlu değil | `audio_hda.artdrv` ile Intel HD Audio (`ich9-intel-hda` + `hda-duplex`) veya AC97 DMA |
| **Ağ** *(isteğe bağlı)* | Açılış için zorunlu değil | `.artdrv` üzerinden Intel e1000 (`8086:100E`), VirtIO-Net veya Realtek RTL8139/8169 |

> **Legacy BIOS Notu:** Legacy BIOS / CSM önyükleme **desteklenmez**. Artan OS yalnızca kendi özel 64-bit UEFI önyükleyicisi (`artan-boot`, `/EFI/BOOT/BOOTX64.EFI`) üzerinden başlar.

> **RAM Kullanım Notları:**
> - **Çekirdek Yığını (Kernel Heap):** **`1 MiB`** olarak başlar (`KERNEL_HEAP_START = 0xFFFFFFFFA0000000`) ve ihtiyaca göre dinamik olarak **`128 MiB`** boyutuna kadar büyür.
> - **UEFI Live ISO Modu:** `artan-boot`, canlı oturumun sabit disk olmadan hızlı ve yazılabilir bir kök dosya sistemine sahip olması için El Torito FAT bölümünün tamamını (`~30.34 MiB`, üst sınır **`96 MiB`**) RAM'e önyükler.

---

## 2. Desteklenen Donanım ve `.artdrv` Sürücü Matrisi

Artan OS, temel açılış ve kurtarma donanımlarını Ring 0 çekirdeğinde tutarken modüler aygıt sürücülerini yalıtılmış Ring 3 `.artdrv` kapsayıcılarında çalıştırır:

| Alt Sistem | Ring 0 Çekirdek / Yedek | Ring 3 `.artdrv` Sürücü | Donanım / Açıklama |
| :--- | :--- | :--- | :--- |
| **Firmware ve Önyükleme** | `artan-boot` (UEFI) | — | GOP, ACPI `RSDP` v1.0/v2.0, El Torito Live ISO RAM diski |
| **Zamanlayıcılar ve SMP** | PIT, PIC, RTC | — | Local APIC / x2APIC, I/O APIC, HPET, `INIT-SIPI-SIPI` (16 çekirdeğe kadar) |
| **Depolama** | AHCI SATA, NVMe, ATA/IDE | — | LBA48 SATA, PCIe NVMe, Legacy IDE, RamFS |
| **Klavye ve Fare** | 8042 PS/2 (`IRQ1`/`IRQ12`) | `usb_xhci.artdrv` | USB 3.x xHCI + HID Klavye, Fare ve Yakalamasız Mutlak Tablet |
| **Ekran Mod Ayarlama** | UEFI GOP doğrusal FB | `display_modeset.artdrv` | Dinamik `1024×768`, `1280×720`, `1600×900`, `1920×1080` (Bochs BGA / VMware SVGA II) |
| **GPU Bağdaştırıcısı** | Sınıf kaydı | `gpu.artdrv` *(+ 3. parti `sample_vendor_gpu.artdrv`)* | PCI GPU listeleme ve kirli-alan (dirty-rect) köprüsü |
| **Ses** | Yazılım mikser kaydı | `audio_hda.artdrv` | Intel HDA / AC97 DMA ses çalma |
| **Ethernet Ağ** | TCP/IP + TLS 1.3 yığını | `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv` | Intel e1000, VirtIO-Net, Realtek RTL8139/8169 |
| **Güç ve Batarya** | Sınıf kaydı | `battery.artdrv` | ACPI EC batarya / AC güç durumu ve Güç Profilleri |
| **Bluetooth** | Sınıf kaydı | `bluetooth.artdrv` | Bluetooth HCI bağdaştırıcısı / sanal HCI denetleyici |
| **Telemetri** | Sınıf kaydı | `sys_telemetry.artdrv` | Gömülü ürün yazılımı içeren (`telemetry.fw`) platform köprüsü telemetrisi |

---

## 3. Desteklenen Dosya Sistemleri ve Biçimler

### Dosya Sistemleri (Birleşik VFS)
| Dosya Sistemi | Erişim | Öne Çıkanlar |
| :--- | :--- | :--- |
| **AFS v1** *(Yerel)* | Okuma / Yazma | Günlüklü WAL, CRC32 süperblok/inode, extent ve satır içi dosya/sembolik bağ, POSIX `mode`/`uid`/`gid`, `mkfs`, `fsck` |
| **FAT12 / FAT16 / FAT32** | Okuma / Yazma | VFAT Uzun Dosya Adları (LFN), FSInfo, ana sistem diski (`FAT16`) ve Live ISO bölümü |
| **ext4** *(ext2/ext3 uyumlu)* | Okuma / Yazma | Extent ağacı (`0xF30A`), klasik blok işaretçileri, sembolik bağlar, POSIX izinleri |
| **NTFS 3.x** | Salt Okunur | `$MFT` + USA düzeltmesi, `$INDEX_ROOT` / `$INDEX_ALLOCATION`, yerleşik/harici `$DATA`, UTF-16LE |
| **RamFS** | Okuma / Yazma | Geçici `/Data/Temp` alanı ve Live ISO kök katmanı |

### Paket, Medya ve Yerelleştirme Biçimleri
- **Yerel Kapsayıcılar:** `.artapp` (Ring 3 uygulamalar), `.artdrv` (Ring 3 sürücüler), `.artloc` (dil paketleri), `.artcut` (masaüstü kısayolları)
- **Görseller:** PNG (çözme + hızlı LZ77 DEFLATE kodlama), JPEG, BMP, GIF, WebP, SVG (vektör simge motoru)
- **Video ve Ses:** RIFF AVI (MJPEG kayıt/oynatma), WAV PCM, MP3 / Ogg / FLAC meta veri ve kapsayıcı çözümleme
- **Yazı Tipleri:** Tam Türkçe UTF-8 kapsamlı (`ç, ğ, ı, İ, ö, ş, ü`) TrueType (`.ttf`)

---

## 4. Desteklenen Sanallaştırma Ortamları

| Hipervizör | Önerilen Yapılandırma |
| :--- | :--- |
| **QEMU (`8+` / `11+`)** | `-machine q35` + OVMF (`edk2-x86_64-code.fd`), `-accel whpx,kernel-irqchip=off` (Windows) / `kvm` (Linux) / `hvf` (macOS) / `tcg,thread=multi` yedeği, `-device qemu-xhci -device usb-kbd`, `-device ich9-intel-hda -device hda-duplex`, `-device e1000`. **Windows derleme betikleri varsayılan olarak `-display sdl` + `-device usb-mouse`** kullanır (GTK3 Win32 `DestroyCursor`/SVG uyarılarını ve QEMU 11.1.0 Windows SDL2 `usb-tablet` kilitlenmesini önler; pencereye tıklayınca fare yakalanır, `Ctrl+Alt+G` ile bırakılır). `--display gtk` / SDL dışı arka uçlarda yakalamasız `-device usb-tablet` kullanılır. |
| **Oracle VirtualBox (`6.1` / `7.x`)** | **Enable EFI** işaretli (zorunlu), İşaret Aygıtı: **USB Tablet** (USB 3.0 xHCI ile) veya PS/2 Fare, `2–4 GiB` RAM, `2–4` CPU, `build/artan-os.iso` optik sürücü olarak bağlanır. |
| **VMware (Workstation / Player)** | **UEFI** açık 64-bit sanal makine, `2–4 GiB` RAM, SATA/NVMe denetleyici, `build/artan-os.iso` bağlanır. |

Adım adım kurulum için [Derleme ve VM Rehberi](build/BUILD-GUIDE.md) belgesine bakın.

---

## 5. Derleme Ortamı (Host) Gereksinimleri

| Gereksinim | Detaylar |
| :--- | :--- |
| **Ana İşletim Sistemi** | Windows 10/11 (`PowerShell`, `CMD` veya `Python 3.8+`), Linux veya macOS |
| **Rust Araç Zinciri** | `rustup` üzerinden `stable` — kök [`rust-toolchain.toml`](../../rust-toolchain.toml) dosyası `rust-src`, `llvm-tools`, `x86_64-unknown-uefi` ve `x86_64-unknown-none` hedeflerini otomatik kurar |
| **Dış Bağımlılıklar** | **Yok.** Sıfır `crates.io` bağımlılığı, sıfır `pip` paketi, sıfır harici ISO/FAT aracı (`xorriso`, `oscdimg`, `mkisofs` gerekmez) |
| **Boş Disk Alanı** | Derleme çıktıları için `~1–2 GiB` (`target/`, `build/artan-disk.img`, `build/artan-os.iso`) |
| **İsteğe Bağlı Emülatör** | `--run` / `--boot-only` için `qemu-system-x86_64` + OVMF yazılımı (`edk2-x86_64-code.fd` / `OVMF.fd`) |
