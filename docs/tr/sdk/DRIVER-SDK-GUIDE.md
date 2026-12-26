# Artan OS Modüler Sürücü SDK Rehberi (`.artdrv`)

Artan OS üç sürücü katmanını destekler: **Çekirdek Önyükleme Sürücüleri** (Ring 0), **Resmî Sistem Sürücüleri** (`/System/Drivers/*.artdrv`, izole Ring 3 — 11 paket) ve **3. Parti Sürücüler** (`/Artan/Drivers/*.artdrv`, izole Ring 3).

## 1. `.artdrv` Kapsayıcı ve Güvenlik
- `ARTDRV\0\x01` başlığı, CRC32 doğrulaması ve `ARTDRV-ED25519-V1\0` dijital imza zinciri (`shared/src/artdrv.rs`).
- En az yetkili donanım kum havuzu (`SYS_DRV_OP = 51`): `pci_match`, `mmio_bars` (UC/NX), `< 4 GiB` bitişik DMA (`dma_max_kib`) ve `io_ports` izin listesi.
- Desteklenen sürücü sınıfları (`drv_class` `0..=12`): `generic`, `storage`, `network`, `display`, `audio`, `input`, `usb`, `bluetooth`, `power`, `sensor`, `virtual`, **`camera`** (`drv_class::CAMERA = 12`).

## 2. `sdk/libartan-drv` ile Sürücü Yazma ve Sınıf Köprüsü
- `ArtanDriver`, `DriverContext`, `MmioRegion`, RAII `DmaBuffer`, `driver_main!` makrosu ve sınıf köprüsü (`PUBLISH_STATE`, `POLL_WORK`, `COMPLETE_WORK` — yüksek bant genişlikli kamera/ses kareleri için **`64 KiB` (`65_536` bayt)** yük sınırı) ile tek dosyalı sürücüler geliştirilebilir (`scripts/build-drv.{py,ps1,bat,sh}`).
- Referans sistem sürücüleri: `audio_hda.artdrv` (Intel HDA AFG jak algılama + Input Stream 0 mikrofon DMA, `dma_max_kib=192`) ve `camera_uvc.artdrv` (`class=camera`, canlı RGB kare akışı).

Ayrıntılı İngilizce referans ve kod örneği için: [`docs/en/sdk/DRIVER-SDK-GUIDE.md`](../../en/sdk/DRIVER-SDK-GUIDE.md).
