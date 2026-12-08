# Artan OS — Mimari ve Klasör Yapısı

Bu belge, **Artan OS** deposunun klasör düzenini, bileşenler arası sorumluluk sınırlarını ve bootloader–çekirdek devir (handoff) sözleşmesini açıklar.

## Klasör Yapısı

```text
Artan OS Core/
├── Cargo.toml              # Workspace tanımı (shared, boot, kernel)
├── rust-toolchain.toml     # Sabitlenen Rust sürümü ve hedef mimariler
├── .cargo/config.toml      # Çekirdek için statik bağlayıcı (linker) ayarları
├── boot/                   # Özel UEFI bootloader (x86_64-unknown-uefi)
│   └── src/
│       ├── main.rs         # UEFI giriş noktası ve boot akışı
│       ├── uefi.rs         # Ham UEFI 2.x tablo ve protokol tanımları
│       ├── elf.rs          # ELF64 segment ayrıştırıcı ve yükleyici
│       ├── paging.rs       # 4 seviyeli x86_64 sayfa tablosu oluşturucu
│       └── serial.rs       # Bootloader COM1 seri port loglayıcı
├── kernel/                 # 64-bit Artan OS çekirdeği (x86_64-unknown-none)
│   ├── linker.ld           # Higher-half bellek düzeni (0xFFFFFFFF80000000)
│   └── src/
│       ├── main.rs         # Çekirdek giriş noktası ve kesme tabanlı kabuk döngüsü
│       ├── io.rs           # x86 port G/Ç yardımcıları (inb, outb, io_wait)
│       ├── sync.rs         # Kesme güvenli spinlock (IrqSpinLock)
│       ├── serial.rs       # Çekirdek COM1 UART sürücüsü
│       ├── font.rs         # Dahili 8x8 ASCII bitmap yazı tipi
│       ├── framebuffer.rs  # GOP doğrusal framebuffer konsolu ve çizim
│       ├── shell.rs        # Tanılama kabuğu (help, mem, heaptest, uptime, clear)
│       ├── arch/           # İşlemci mimarisi tabloları ve sistem çağrıları
│       │   ├── mod.rs
│       │   ├── gdt.rs
│       │   ├── idt.rs
│       │   └── syscall.rs
│       ├── task/           # Zamanlayıcı, süreç CR3 ve Ring 3 ELF64 yükleyici
│       │   ├── mod.rs
│       │   ├── elf_loader.rs
│       │   └── user.rs
│       ├── memory/         # Bellek yönetimi (PMM, 4-seviyeli VMM, Kernel Heap)
│       │   ├── mod.rs
│       │   ├── pmm.rs
│       │   ├── vmm.rs
│       │   └── heap.rs
│       ├── fs/             # Birleşik Artan OS Overlay VFS (FAT + RamFS)
│       │   ├── mod.rs
│       │   ├── fat.rs
│       │   └── ramfs.rs
│       ├── ui/             # Artan UI Masaüstü, Bileşen Kütüphanesi, Efekt Motoru ve Görsel Çözücü
│       │   ├── mod.rs
│       │   ├── compositor.rs
│       │   ├── effects.rs
│       │   ├── animation.rs
│       │   ├── desktop.rs
│       │   ├── kit/        # Artan UI Sistem Bileşen Kütüphanesi (Button, TextBox, Slider, ListView...)
│       │   ├── apps/       # Yerleşik Masaüstü Uygulamaları (Terminal, FileManager, Monitor, Settings, UiKit)
│       │   └── image/      # Sıfırdan PNG (Zlib/DEFLATE) ve JPEG (SOF0/SOF2) çözücüleri
│       │       ├── mod.rs
│       │       ├── png.rs
│       │       └── jpeg.rs
│       └── drivers/        # Donanım sürücüleri (PIC, PIT, RTC, PS/2 Klavye+Fare, PCI, AHCI)
│           ├── mod.rs
│           ├── pic.rs
│           ├── timer.rs
│           ├── rtc.rs
│           ├── keyboard.rs
│           ├── mouse.rs
│           ├── pci.rs
│           └── ahci.rs
├── user/                   # Ring 3 kullanıcı alanı SDK (libartan) ve ELF64 uygulamaları
│   ├── linker.ld           # Kullanıcı alanı bellek düzeni (0x0000000000400000)
│   └── src/
│       ├── lib.rs          # Sistem çağrısı sarmalayıcıları ve _start
│       └── bin/
│           ├── hello.rs    # /Artan/Apps/hello.elf
│           ├── note.rs     # /Artan/Apps/note.elf (kalıcı not uygulaması)
│           ├── sysinfo.rs  # /System/Apps/sysinfo.elf
│           └── listdir.rs  # /System/Apps/listdir.elf
├── assets/                 # Sistem logosu, simgesi ve duvar kağıtları
│   ├── Images/             # -> /System/ui/Images (logo.png, artan-icon.png)
│   └── Wallpapers/         # -> /System/ui/Wallpapers (wallpaper_01..09.jpg, lisanslar)
├── shared/                 # Bootloader ve çekirdek arası ortak ABI tipleri
│   └── src/lib.rs
├── scripts/                # Windows derleme, FAT16 disk imajı ve QEMU betikleri
│   ├── build.ps1
│   └── FatDiskBuilder.cs
└── docs/                   # Türkçe (tr/) ve İngilizce (en/) dokümantasyon
```

## Bileşen Sorumlulukları

| Bileşen | Hedef (Target) | Sorumluluk |
| :--- | :--- | :--- |
| `artan-shared` | Ortak (`#![no_std]`) | `#[repr(C)]` uyumlu `BootInfo`, `FramebufferInfo` ve `MemoryRegion` yapılarını tanımlar. |
| `artan-boot` | `x86_64-unknown-uefi` | UEFI ortamında çalışır; donanım bilgisini toplar, `kernel.elf` dosyasını yükler, sayfalama kurar ve çekirdeğe geçer. |
| `artan-kernel` | `x86_64-unknown-none` | `0xFFFFFFFF80000000` adresinde çalışan asıl 64-bit çekirdektir. |

## Boot Devir Sözleşmesi (Handoff Contract)

Bootloader (`artan-boot`), `ExitBootServices` sonrasında System V AMD64 çağrı kuralıyla (`extern "sysv64"`) çekirdeğin `kernel_main(boot_info: *const BootInfo)` fonksiyonunu çağırır:

1. `BootInfo::magic` alanı `0x4E54_5241` (`"ARTN"`) değerini taşır.
2. `framebuffer` alanı GOP tarafından sağlanan piksel tamponunun adresini, çözünürlüğünü ve renk formatını içerir.
3. `memory_map_addr` ve `memory_map_len`, UEFI bellek haritasından sadeleştirilmiş `MemoryRegion` dizisini gösterir.
4. `rsdp_addr`, ACPI tablolarına erişim için RSDP fiziksel adresini tutar.
