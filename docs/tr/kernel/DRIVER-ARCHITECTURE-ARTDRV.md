# Faz 21 — Modüler `.artdrv` Sürücü Mimarisi, Çekirdek Sürücü Yöneticisi ve Sürücü SDK'sı

Bu aşamada Artan OS, yerleşik önyükleme sürücülerine (Ring 0) ek olarak **Resmî Sistem Sürücüleri** (`/System/Drivers/*.artdrv`), **ileride geliştirilecek birinci parti sürücüler** ve **3. Parti Donanım Üreticisi Sürücüleri** (`/Artan/Drivers/*.artdrv`) için tam yalıtımlı, CRC32 + RFC 8032 Ed25519 imzalı modüler `.artdrv` sürücü mimarisine ve **`sdk/libartan-drv`** geliştirici kitine kavuşturuldu.

## 1. Üç Katmanlı Sürücü Mimarisi
1. **Çekirdek Önyükleme Sürücüleri (Ring 0):** Kesme denetleyicisi (`APIC/HPET/SMP`), PCI veri yolu, kök depolama (`AHCI`/`NVMe`/`ATA-IDE`), ekran/GOP ve `xHCI`/`PS2` giriş yığını çekirdekte kalır.
2. **Resmî Sistem `.artdrv` Sürücüleri (`/System/Drivers/*.artdrv`):** `ARTDRV_FLAG_SYSTEM` bayraklı, ASLR + 4 KiB Yığın Koruma Sayfası + `W^X` korumalı ayrı Ring 3 adres uzayında çalışan modüler sistem sürücüleri.
3. **3. Parti Üretici `.artdrv` Sürücüleri (`/Artan/Drivers/*.artdrv`):** `ARTDRV_FLAG_THIRD_PARTY` bayraklı, manifest tabanlı en az yetki (*least-privilege*) donanım iznine sahip harici sürücüler. Herhangi bir sürücü çökse dahi çekirdek etkilenmez ve tüm DMA/MMIO kaynakları otomatik geri alınır.

## 2. `.artdrv` Tek Dosya İkili Biçimi ve Ed25519 İmzalama
- **Kapsayıcı Tanımı (`shared/src/artdrv.rs`):** `ARTDRV\0\x01` sihirli başlığı, bütün gövde üzerinde IEEE 802.3 CRC32 denetimi ve 8 bayt hizalı bölüm tablosu (`MANIFEST`, `ELF64`, `FIRMWARE`, `CONFIG`, `SIGNATURE`).
- **Kriptografik Güven (`kernel/src/crypto/pkg_sign.rs`):** `ARTDRV-ED25519-V1\0` etki alanı ayrımıyla RFC 8032 Ed25519 imzalama/doğrulama; resmî Artan kök anahtarı ve `/Data/System/trusted_keys.cfg` üzerinden güvenilen 3. parti üretici anahtarları desteklenir. Değiştirilmiş (*tampered*) sürücüler kesin olarak reddedilir.

## 3. Çekirdek Sürücü Yöneticisi ve Donanım İzin Kum Havuzu (`SYS_DRV_OP = 51`)
- **`kernel/src/drivers/artdrv.rs`:** Açılışta `/System/Drivers` ve `/Artan/Drivers` dizinlerini tarar, imzası güvenilen ve `autoload=true` olup donanımı PCI üzerinde eşleşen sürücüleri otomatik yükler (`init_and_autoload`).
- **PID Bazlı Donanım Yetkisi (`DriverGrant`):**
  - **PCI Eşleştirme ve Başlık Koruması (`pci_match`):** Sadece manifestte bildirilen `VVVV:DDDD`, `VVVV:*` veya `class:CC:SS` cihazlarına `CFG_READ`/`CFG_WRITE`/`ENABLE_BUSMASTER` izni verilir. Tüm `0xCF8`/`0xCFC` PCI yapılandırma erişimleri `PCI_CFG_LOCK` (`kernel/src/drivers/pci.rs`) altında serileştirilir ve `op_pci_cfg_write` Ring 3 sürücülerin standart PCI başlık/BAR yazmaçlarına (`0x00..=0x3F`) yazmasını engeller.
  - **BAR MMIO Eşleme (`MAP_BAR`):** Sadece `mmio_bars` listesinde izin verilen BAR indeksleri, `probe_bar_size` ile donanımdan ölçülen gerçek boyutlarıyla UC/NX korumasıyla (`current_task_map_phys_region`) sürücünün adres uzayına eşlenir.
  - **Bitişik `< 4 GiB` DMA Tamponları (`DMA_ALLOC`/`DMA_FREE`):** `dma_max_kib` sınırına kadar sıfırlanmış fiziksel bitişik DMA sayfaları tahsis edilir; sürücü kapandığında veya çöktüğünde (`on_pid_exit`) çekirdek, DMA çerçevelerini serbest bırakmadan önce yetkili tüm cihazlarda PCI **Bus Master (bit 2)** bayrağını devre dışı bırakarak devam eden DMA aktarımlarını durdurur.
  - **I/O Port Beyaz Listesi (`IO_READ`/`IO_WRITE`):** Manifest `io_ports` aralığı dışındaki tüm port erişimleri `[ARTDRV-SEC]` güvenlik günlüğüyle engellenir.
  - **Gömülü Firmware (`GET_FIRMWARE`):** `.artdrv` içindeki `FIRMWARE` bölümü çekirdek doğrulamasından sonra sürücüye aktarılır.

## 4. Resmi Sürücü SDK'sı (`sdk/libartan-drv`) ve Sistem / 3. Parti `.artdrv` Sürücüleri
- **`sdk/libartan-drv`:** `ArtanDriver` yaşam döngüsü (`on_probe`, `on_start`, `on_poll`, `on_stop`), `DriverContext`, `MmioRegion`, RAII `DmaBuffer`, `driver_main!` makrosu, `list_drivers()` ve sınıf köprüsü (`PUBLISH_STATE`, `POLL_WORK`, `COMPLETE_WORK`, `GET_PCI_IO_BAR`).
- **Hibrit Model Kapsamında `.artdrv`'ye Dönüştürülen 10 Sistem Sürücüsü + Platform Telemetri = 11 Resmî Sistem Sürücüsü (`/System/Drivers/`):**
  - `bluetooth.artdrv` (`artan.drv.bluetooth`): PCI Wireless HCI (`0D:11`) & sanal Bluetooth HCI denetleyici yönetimi.
  - `battery.artdrv` (`artan.drv.battery`): İzinli `0x0062`/`0x0066` portlarıyla ACPI Embedded Controller güç/batarya telemetrisi ve çekirdekteki gerçek **ACPI AML** (`DSDT`/`SSDT`/`ECDT`, `_BIF`/`_BST`/`_PSR`/`_TMP`/`_CRT`) ayrıştırıcısı ile köprülenmiş pil/termal ölçüm.
  - `gpu.artdrv` (`artan.drv.gpu`): PCI sınıf `0x03:*` ekran kartı ve BAR0 VRAM envanteri.
  - `display_modeset.artdrv` (`artan.drv.display_modeset`): Bochs VBE/BGA (`0x01CE`–`0x01D0`) & VMware SVGA II (`15AD:0405`, `pci_io_bars=0`) canlı çözünürlük değiştirme sürücüsü (temel UEFI GOP çekirdekte kalır).
  - `audio_hda.artdrv` (`artan.drv.audio_hda`, `dma_max_kib=192`): Intel HD Audio (`04:03` CORB/RIRB + AFG DAC/ADC/Hoparlör/Kulaklık/Mikrofon pin taraması, `0xF0900` canlı jak algılama, canlı çıkış yönlendirme ve Input Stream 0 DMA 16 kHz mikrofon yakalama) & AC'97 (`04:01`) asenkron 48 kHz stereo ses sürücüsü; çekirdekteki 8 kanallı uygulama bazlı yazılım PCM mikserine bağlıdır (durdurulursa PC Speaker'a geri döner).
  - `camera_uvc.artdrv` (`artan.drv.camera_uvc`, `drv_class::CAMERA = 12`): UVC / sanal kamera akış sürücüsü; `64 KiB` (`65_536` bayt) `COMPLETE_WORK` sınıf köprüsüyle çekirdeğe canlı video kareleri aktararak `/System/Apps/camera.artapp` (PNG fotoğraf & AVI video) ve üst panel kamera gizlilik göstergesini besler.
  - `net_e1000.artdrv`, `net_virtio.artdrv`, `net_rtl81xx.artdrv`: Intel Gigabit `e1000`, VirtIO-Net Split Virtqueue ve Realtek `RTL8139`/`RTL8169`/`RTL8168` Ring 3 DMA Ethernet NIC sürücüleri (çekirdek TCP/IP/TLS 1.3 yığınına sınıf köprüsüyle bağlı).
  - `usb_xhci.artdrv` (`artan.drv.usb_xhci`): USB 3.x xHCI Host Controller, canlı HID Report Descriptor çözümleyici (`kernel/src/drivers/keyboard.rs` içinde PS/2 `IRQ1` ile birlikte `KEY_QUEUE_LOCK` MPSC yarış korumalı klavye, fare, mutlak USB tablet; PS/2 yedek girişi devrede kalır), **Faz 25B Bulk-Only Transport (BOT) + SCSI USB Depolama** (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), `/Volumes/<etiket>` sıcak bağlama & `eject` güvenli çıkar ve USB Ses (UAC) / USB Video (UVC) sınıf keşfi.
  - `sys_telemetry.artdrv` (`artan.drv.sys_telemetry`): PCI Host Bridge (`class:06:00`), `< 4 GiB` DMA tahsisi ve gömülü `assets/telemetry.fw` firmware doğrulaması.
- **Sistem Hizmeti Koruması & Hizmet Yöneticisi:** Çekirdek (`kill_pid_checked` / `SYSCALL_ERR_PROTECTED`), `.artdrv` sürücü süreçlerinin doğrudan sonlandırılmasını engeller ve bildirim üretir. **Sistem İzleyici (`monitor.artapp`)** İşlemler sekmesinde `[SVC]` korumalı hizmet uyarısı ve **Hizmetler** sekmesinde (`Başlat`, `Durdur`, `Yeniden Başlat`) + `service <list|start|stop|restart>` kabuk yönetimi sunar.
- **3. Parti Üretici Sürücüsü (`/Artan/Drivers/sample_vendor_gpu.artdrv`):** PCI ekran denetleyicisi `BAR0` MMIO eşlemesi ve yetkisiz `0x03F8` port engelleme öz-doğrulaması.
- **Statik `loaded.txt` Kaldırıldı:** Eski statik `/System/Drivers/loaded.txt` dosyası kaldırılarak gerçek `/System/Drivers/*.artdrv` paketleri ve `drv list` canlı envanteri tek doğruluk kaynağı haline getirildi.

## 5. Çapraz Platform Paketleyici ve Yönetim Araçları
- **Paketleyiciler:** Sıfır dış bağımlılıklı, SHA-256 bit-özdeş `scripts/lib/artdrv_packer.py` ve `scripts/dotnet/ArtDrvPacker.cs`; bağımsız sürücü derleme betikleri `scripts/build-drv.{py,ps1,bat,sh}` (`--system`, `--third-party`, `--firmware`, `--key`, `--unsigned`) ve `build.py`/`build.ps1` otomatik entegrasyonu.
- **Kabuk ve Donanım Yöneticisi:** `drv list`, `drv info`, `drv verify`, `drv load [--allow-unsigned]`, `drv unload`, `drv install`, `drv scan` komutları; **Donanım Yöneticisi** (`devices.artapp`) Sistem & Sürücüler sekmesi ve **Dosya Yöneticisi** `.artdrv` tanıma desteği.
- **Geliştirici Kılavuzu:** [`docs/tr/sdk/DRIVER-SDK-GUIDE.md`](../sdk/DRIVER-SDK-GUIDE.md).
