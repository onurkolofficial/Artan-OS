# Artan OS Bağımsız Uygulama Mimarisi

Tüm Artan OS sistem ve kullanıcı uygulamaları, özel 4 seviyeli `CR3` sayfa tabloları, dinamik `SYS_BRK` yığını ve Paylaşımlı Bellek (`SHM`) Pencere Sunucusu ile **izole Ring 3 (`CPL = 3`) süreçleri** olarak çalışır.

## 1. İki Katmanlı Çökme Koruması
1. **Katman 1 — Ring 0 Çekirdek Kurtarma Ekranı (`kernel/src/crash.rs`):** Çekirdek paniği veya Ring 0 istisnalarında sıfır tahsisli doğrudan GOP kurtarma ekranı ve `[R] Yeniden Başlat` / `[S] Kapat`.
2. **Katman 2 — Ring 3 Uygulama Hata Yalıtımı:** Herhangi bir `.artapp` çökmesi (`#PF`, `#GP`, `panic!`) yalnızca o süreci sonlandırır; pencere, `CR3` ve `SHM` otomatik temizlenir, kayıt `/Data/Logs/System/crash*.log` içine yazılır ve grafik Çökme Geri Bildirim Diyaloğu açılır.

## 2. Standart Artan MVC Klasör Yapısı
```text
apps/artan_<ad>/
├── .cargo/config.toml        # ../../sdk/libartan/linker.ld
├── Cargo.toml                # Saf #![no_std] (yalnızca libartan & libartan-ui)
├── app.manifest              # .artapp paket üst verisi
├── assets/icon.png           # Gömülü 48×48 RGBA PNG simge
├── locales/                  # en-US.artloc ve tr-TR.artloc çeviri paketleri
└── src/
    ├── main.rs               # Modül bağlantısı + libartan::entry_point!(app::run)
    ├── app.rs                # Pencere durumu, AppHandler yaşam döngüsü ve run()
    ├── id.rs                 # artan_ids! bileşen kimlikleri (getById(id::...) / getById("..."))
    ├── data/                 # Kalıcı depo (/Data/Apps/{app.id}/) ve servis bağdaştırıcıları
    ├── models/               # Saf alan durumu ve AppRoute yönlendirme modelleri
    ├── layouts/              # Tamsayı düzen hesapları ve ViewTree kaydı
    ├── controllers/          # Girdi, kısayol ve durum yönetimi
    └── views/                # ViewTree dikdörtgenleri üzerinden saf Canvas çizimi
```

Yeni bir MVC projesi üretmek için: `python scripts/new-app.py <ad> --layout csd|tabs|sidebar|split|cli`.

## 3. SHM Pencere Akışı
`SYS_SHM_CREATE` → `SYS_SHM_MAP` → `SYS_WIN_CREATE` → `Canvas` (`Color::TRANSPARENT` buzlu cam geçirgenliği) → `SYS_WIN_PRESENT` → `SYS_WIN_POLL_EVENT`.

Ayrıntılı rehberler: [`MVC-ARCHITECTURE.md`](../sdk/MVC-ARCHITECTURE.md) · [`docs/en/development/APP-ARCHITECTURE.md`](../../en/development/APP-ARCHITECTURE.md).
