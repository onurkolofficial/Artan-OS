# Artan OS Bağımsız Uygulama Mimarisi

Tüm Artan OS sistem ve kullanıcı uygulamaları, özel 4 seviyeli `CR3` sayfa tabloları, dinamik `SYS_BRK` yığını ve Paylaşımlı Bellek (`SHM`) Pencere Sunucusu ile **izole Ring 3 (`CPL = 3`) süreçleri** olarak çalışır.

## 1. İki Katmanlı Çökme Koruması
1. **Katman 1 — Ring 0 Çekirdek Kurtarma Ekranı (`kernel/src/crash.rs`):** Çekirdek paniği veya Ring 0 istisnalarında sıfır tahsisli doğrudan GOP kurtarma ekranı ve `[R] Yeniden Başlat` / `[S] Kapat`.
2. **Katman 2 — Ring 3 Uygulama Hata Yalıtımı:** Herhangi bir `.artapp` çökmesi (`#PF`, `#GP`, `panic!`) yalnızca o süreci sonlandırır; pencere, `CR3` ve `SHM` otomatik temizlenir, kayıt `/Data/Logs/System/crash*.log` içine yazılır ve grafik Çökme Geri Bildirim Diyaloğu açılır.

## 2. Standart Klasör Yapısı
```text
apps/artan_<ad>/
├── .cargo/config.toml        # ../../sdk/libartan/linker.ld
├── Cargo.toml                # Saf #![no_std] (yalnızca libartan & libartan-ui)
├── app.manifest              # .artapp paket üst verisi
├── assets/icon.png           # Gömülü 48×48 RGBA PNG simge
├── locales/                  # Opsiyonel .artloc çeviri paketleri
└── src/                      # main.rs, app.rs, ui/layouts/data modülleri
```

## 3. SHM Pencere Akışı
`SYS_SHM_CREATE` → `SYS_SHM_MAP` → `SYS_WIN_CREATE` → `Canvas` (`Color::TRANSPARENT` buzlu cam geçirgenliği) → `SYS_WIN_PRESENT` → `SYS_WIN_POLL_EVENT`.

Ayrıntılı İngilizce referans için: [`docs/en/development/APP-ARCHITECTURE.md`](../../en/development/APP-ARCHITECTURE.md).
