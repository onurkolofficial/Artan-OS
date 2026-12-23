# Artan OS Modüler Sürücü SDK Rehberi (`.artdrv` v1)

Artan OS üç sürücü katmanını destekler: **Çekirdek Önyükleme Sürücüleri** (Ring 0), **Resmî Sistem Sürücüleri** (`/System/Drivers/*.artdrv`, izole Ring 3) ve **3. Parti Sürücüler** (`/Artan/Drivers/*.artdrv`, izole Ring 3).

## 1. `.artdrv` v1 Kapsayıcı ve Güvenlik
- `ARTDRV\0\x01` başlığı, CRC32 doğrulaması ve `ARTDRV-ED25519-V1\0` dijital imza zinciri (`shared/src/artdrv.rs`).
- En az yetkili donanım kum havuzu (`SYS_DRV_OP = 51`): `pci_match`, `mmio_bars` (UC/NX), `< 4 GiB` bitişik DMA (`dma_max_kib`) ve `io_ports` izin listesi.

## 2. `sdk/libartan-drv` ile Sürücü Yazma
`ArtanDriver`, `DriverContext`, `MmioRegion`, RAII `DmaBuffer` ve `driver_main!` makrosu ile tek dosyalı sürücüler geliştirilebilir (`scripts/build-drv.{py,ps1,bat,sh}`).

Ayrıntılı İngilizce referans için: [`docs/en/sdk/DRIVER-SDK-GUIDE.md`](../../en/sdk/DRIVER-SDK-GUIDE.md).
