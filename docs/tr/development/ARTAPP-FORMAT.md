# Artan OS Uygulama Konteyneri Biçimi (`*.artapp` v1)

Artan OS her bağımsız Ring 3 uygulamasını CRC32 doğrulamalı, isteğe bağlı Ed25519 imzalı **tek dosya ikili konteyner (`*.artapp`)** olarak paketler.

## İkili Düzen (Little-Endian)
- `0x00` — **`ArtAppHeader` (32 B):** `magic="ARTAPP\0\x01"`, `version=1`, `arch=1 (x86_64)`, `section_count`, `total_size`, `payload_crc32`, `flags` (`INSTALLER`, `SIGNED`).
- `0x20` — **`ArtAppSection[]` (32 B × adet):** `1=MANIFEST`, `2=ELF64`, `3=ICON_PNG`, `4=ASSETS`, `5=LOCALES`, `6=INSTALL_PAYLOAD`, `7=SIGNATURE`.
- Hizalı bölüm verileri (8 bayt hizalama).

## Paketleme Komutları
```powershell
.\scripts\build-app.ps1 apps\artan_calculator -Release
python scripts/build.py --iso
```

Ayrıntılı İngilizce referans için: [`docs/en/development/ARTAPP-FORMAT.md`](../../en/development/ARTAPP-FORMAT.md).
