# Artan OS — Faz 5A: Depolama, AHCI SATA, FAT ve VFS

Bu belge, **Faz 5A** kapsamında sıfırdan geliştirilen PCI veri yolu tarayıcısını, **AHCI 1.3 SATA DMA** blok sürücüsünü, **FAT12/16/32** dosya sistemi okuyucusunu, yazılabilir **RamFS** bellekte dosya sistemini ve birleşik **VFS (Virtual File System)** katmanını açıklar.

## 1. PCI Tarayıcı ve AHCI SATA Blok Sürücüsü (`kernel/src/drivers/`)

- **PCI Tarayıcı (`pci.rs`):** `0xCF8` / `0xCFC` portları üzerinden PCI veri yolunu tarar, `class=0x01, subclass=0x06, prog_if=0x01` (AHCI 1.0 SATA HBA) denetleyicisini bulur, PCI Komut yazmacında **Bus Master DMA** ve **MMIO** bitlerini etkinleştirip `BAR5` (`ABAR`) fiziksel adresini döndürür.
- **AHCI DMA Sürücüsü (`ahci.rs`):**
  1. `vmm::ensure_mmio_mapped` ile HBA MMIO yazmaçlarını önbelleksiz (`PCD | PWT`) eşler ve `GHC.AE` bitini açar.
  2. Aktif SATA disk portunu (`SATA_SIG_ATA = 0x00000101`) durdurup `CLB`, `FB` ve `CTBA` yapılarını PMM'den ayrılan taze `4 KiB` fiziksel çerçevelere taşır (UEFI tamponlarına bağımlılık kalmaz).
  3. `IDENTIFY DEVICE` (`0xEC`) komutuyla disk modelini (`QEMU HARDDISK`), toplam sektör sayısını ve `LBA48` / `LBA28` desteğini okur.
  4. `READ DMA EXT` (`0x25`) ve `READ DMA` (`0xC8`) komutlarıyla 512 baytlık sektörleri donanım DMA üzerinden okur.

## 2. Dosya Sistemleri ve Birleşik VFS (`kernel/src/fs/`)

| Bağlama Noktası | Arka Uç | Özellikler |
| :--- | :--- | :--- |
| `/` | Sanal Kök | Aktif bağlama noktalarını (`/disk`, `/ram`) listeler. |
| `/disk` | `fat.rs` (AHCI SATA) | MBR, GPT ve ham VBR bölümlerini algılar; **FAT12 / FAT16 / FAT32** ve hem `8.3` kısa adları hem **VFAT Uzun Dosya Adlarını (`LFN`)** destekler. |
| `/ram` | `ramfs.rs` (Bellek İçi) | Hiyerarşik okuma/yazma/silme/dizin oluşturma (`write`, `mkdir`, `rm`) destekler. |

## 3. Kabuk Komutları ve Sistem Çağrıları

- **Kabuk (`shell.rs`):** `ls [yol]`, `cat <yol>`, `write /ram/<dosya> <metin>`, `mkdir /ram/<dizin>`, `rm /ram/<yol>` ve `disk` komutları eklendi.
- **Sistem Çağrıları (`arch/syscall.rs`):** Faz 5B kullanıcı alanı ELF uygulamaları için `SYS_READ_FILE = 6` ve `SYS_WRITE_FILE = 7` eklendi.
