# Artan OS — Faz 5B: Yerel Klasör Hiyerarşisi, Kullanıcı Alanı SDK (`libartan`) ve ELF64 Yükleyici

Bu belge, **Faz 5B** kapsamında hayata geçirilen **Artan OS yerel dizin yapısını**, süreç başına izole sanal adres alanlarını (`CR3`), **Ring 3 ELF64 program yükleyicisini** ve bağımsız Rust kullanıcı alanı uygulamalarını (`user/`) açıklar.

## 1. Artan OS Yerel Kök Hiyerarşisi (`/`)

Artan OS; `/bin`, `/etc`, `/usr` gibi Linux/POSIX kalıpları yerine doğrudan `/` altında kendi özgün dizin mimarisini kullanır. Birleşik **Overlay VFS** (`kernel/src/fs/mod.rs`), donanım **AHCI SATA FAT** diskini taban katman olarak, yazılabilir **RamFS** katmanını ise çalışma zamanı katmanı olarak tek bir `/` ağacında birleştirir:

```text
/
├── Boot/                   # Çekirdek (kernel.elf) ve önyükleme ayarları (yazma korumalı)
├── Artan/
│   ├── Users/              # Kullanıcı ev dizinleri ve belgeleri
│   └── Apps/               # Kullanıcı uygulamaları (ör. hello.elf)
├── Data/
│   ├── Artan/              # Uygulama verileri
│   ├── System/             # Sistem çalışma verileri
│   └── Temp/               # Geçici çalışma dosyaları (ör. last_sysinfo.txt)
└── System/
    ├── Apps/               # Sistem araçları (sysinfo.elf, listdir.elf, yazma korumalı)
    ├── Drivers/            # Sürücü tanımları ve modüller
    ├── Fonts/              # Sistem yazı tipleri
    ├── Languages/          # Dil paketleri (tr-TR.txt, en-US.txt)
    ├── Logs/               # Sistem günlükleri (boot.log)
    └── ui/
        ├── Themes/         # Arayüz temaları (artan-ui.cfg)
        ├── Cursors/        # İmleç tanımları (default.cur)
        └── Images/         # Arayüz görselleri
```

## 2. Süreç Başına İzole `CR3` Adres Alanı ve ELF64 Yükleyici (`kernel/src/task/elf_loader.rs`)

- **Özel `PML4` (`CR3`):** Her `Ring 3` ELF süreci için `vmm::create_user_address_space` ile taze bir `4 KiB` `PML4` çerçevesi ayrılır; üst yarı çekirdek girişleri (`256..512`) kopyalanırken alt yarı (`0..255`) tamamen o sürece özeldir.
- **ELF64 Segment Yükleme:** `PT_LOAD` bölümleri `0x0000_0000_0040_0000` taban adresinden itibaren sayfa izinleriyle (`PF_W -> WRITABLE`, `!PF_X -> NO_EXECUTE`, `PAGE_USER`) eşlenir; ayrıca `0x0000_7FFF_FFFF_0000` altında `32 KiB` (`NX`) kullanıcı yığını ve komut satırı argümanları `(rdi=arg_ptr, rsi=arg_len)` hazırlanır.
- **Sızıntısız Geri Toplama:** Sürece ait tüm kod/veri/yığın çerçeveleri ile alt yarı sayfa tablosu çerçeveleri (`PT`/`PD`/`PDPT`/`PML4`) `Task::owned_frames` listesinde tutulur; süreç `SYS_EXIT` veya hata ile sonlandığında `reap_zombies` tarafından eksiksiz olarak PMM'e iade edilir.

## 3. Kullanıcı Alanı SDK (`user/` — `libartan`) ve Yerleşik Uygulamalar

- `user/src/lib.rs` (`libartan`): `#![no_std]` sistem çağrısı sarmalayıcıları (`write_str`, `read_file`, `write_file`, `list_dir`, `getpid`, `uptime_ms`, `exit`), `print!` / `println!` makroları ve `entry_point!` giriş makrosu.
- `/Artan/Apps/hello.elf`: Komut satırı argümanını ve `/System/Languages/tr-TR.txt` dil dosyasını okuyarak kullanıcıyı selamlar.
- `/System/Apps/sysinfo.elf`: `PID`, çalışma süresi ve `/System/ui/Themes/artan-ui.cfg` temasını sorgulayıp `/Data/Temp/last_sysinfo.txt` raporunu yazar.
- `/System/Apps/listdir.elf`: `SYS_LIST_DIR` çağrısıyla herhangi bir Artan OS dizinini `Ring 3` içinden listeler.
