# Faz 14–15D: `.artapp` Uygulama Mimarisi, SDK, Kurtarma Ortamı ve UEFI Live ISO

Bu belge **Faz 14** (`.artapp` tek dosya ikili konteyner, Ring 3 çökme yalıtımı, `libartan` / `libartan-ui` SDK ve `.artloc` yerelleştirme) ile **Faz 15A–15D** (Ring 0 Kurtarma Ortamı, Önyükleme/Kilit Ekranları, 8 Biçimli Görsel Çözücü ve Önyüklenebilir UEFI Live ISO) alt sistemlerini belgelemektedir.

## 1. Faz 14 — `.artapp` Konteyneri, Çökme Yalıtımı ve Ring 3 SDK
- **`.artapp` İkili Konteyner Biçimi (`shared/src/artapp.rs`, `tools/artapp-pack`):** Tek dosya ikili biçim (`"ARTAPP\0\0"` sihirli başlığı + IEEE 802.3 CRC32 bütünlük doğrulaması) içinde uygulama manifesti (`app.manifest`), ELF64 çalıştırılabilir ikili, PNG uygulama simgesi ve isteğe bağlı `.artloc` dil paketleri (veya `setup` yükleyici bölümü) saklanır.
- **Ring 3 Çökme Koruması (`kernel/src/crash.rs`, `kernel/src/arch/idt.rs`):** Kullanıcı uzayındaki bir uygulama `#PF`, `#GP`, `#UD`, `#DE` gibi donanım hatası ürettiğinde yalnızca ilgili görev sonlandırılır; çekirdek ve masaüstü kesintisiz çalışmaya devam eder, hata raporu `/Data/Logs/System/crash_*.log` altına kaydedilir ve kullanıcıya "Yeniden Başlat / Kapat" kurtarma diyaloğu sunulur.
- **Geliştirici SDK'sı (`sdk/libartan`, `sdk/libartan-ui`):** Bağımsız `#![no_std]` Ring 3 uygulamalar için `ArtanApp` + `ArtanWindow` yaşam döngüsü (`onCreate`, `onStart`, `onMouseMove`, `onMouseDown`, `onKeyDown`, `onThemeChanged`, `onLanguageChanged`, `onClose`), `libartan::locale` (`.artloc` sözlükleri), `libartan::logger` (`/Data/Logs/{app.id}/log.txt`), `libartan::clipboard`, `libartan::dnd` ve `libartan::notify` arayüzleri.
- **Standart Veri ve Günlük Hiyerarşisi:**
  - Sistem uygulamaları: `/System/Apps/*.artapp`
  - Kullanıcı uygulamaları: `/Artan/Apps/*.artapp`
  - Uygulama verileri: `/Data/Apps/{app.id}/*`
  - Uygulama ve sistem günlükleri: `/Data/Logs/{app.id}/log.txt` ve `/Data/Logs/System/crash*`
  - Kullanıcı ev dizinleri: `/Artan/Users/<kullanici>/{Desktop,Documents,Downloads,Pictures,Videos}`

## 2. Faz 15A — Çekirdek İçi Kurtarma Ortamı (`Ring 0`) ve `fsck`
- **`kernel/src/recovery.rs`:** Ring 3 uygulamalardan, kullanıcı yapılandırmalarından ve TrueType yazı tiplerinden tamamen bağımsız çalışan çekirdek içi grafik kurtarma menüsü ve etkileşimli `recovery>` kabuğu.
- **FAT16/FAT32 Bütünlük Denetimi ve Onarımı (`fs::fat::audit_and_repair`):** FAT1/FAT2 ayna eşitleme, küme zinciri döngü/çapraz bağlantı kontrolü, sahipsiz küme geri kazanımı ve eksik temel VFS klasörlerinin onarımı (`fsck`, `fsck repair`).
- **Paket Doğrulama ve Güvenli Önyükleme:** Tüm `.artapp` (CRC32) ve `.artloc` paketlerinin doğrulanması, UI/otomatik başlatma sıfırlama, varsayılan yönetici hesabı kurtarma, `/Data/System/boot_mode.cfg` (`normal|safe|recovery`, `once=true`) ve erken önyükleme `F8` (Güvenli Kip) / `F9` (Kurtarma Ortamı) kısayolları.

## 3. Faz 15B & 15C — Önyükleme, Kilit Ekranı, Çoklu Oturum ve Görsel Çözücüler
- **Önyükleme ve Güç Geçiş Ekranları (`kernel/src/ui/boot_splash.rs`):** Düz siyah (`#000000`) arkaplanda Artan logosu + Q4 SDF anti-aliased dönen halka animasyonu, `/Data/System/pending_update.cfg` çevrimdışı güncelleme ekranı, tema uyumlu sade Hoş Geldiniz ekranı ve tam ekran `Kapatılıyor...` / `Yeniden başlatılıyor...` ekranları.
- **Tam Ekran Kilit Ekranı ve Çok Kullanıcılı Oturum (`lock_screen.rs`, `security.rs`):** Yalnızca duvar kağıdı üzerinde köşe widget'larıyla çalışan gizlilik odaklı kilit/giriş ekranı, Oturumu Kapat (`logout`) ve Kullanıcı Değiştir (`switchuser`) akışları.
- **2 Kipli Artan Başlatıcı & Dockbar:** Panel / Tam Ekran, Izgara / Liste, A–Z / Düz sıralama, S/M/L simge boyutları; sürükle-bırak sıralamalı Dockbar ve yüzey bazlı (Panel / Pencere / Başlatıcı) bulanıklık/saydamlık + Güç Tasarrufu efekt geçersiz kılması.
- **8 Biçimli Çekirdek Görsel Çözücü (`kernel/src/image/`):** Sıfır dış bağımlılıkla `PNG`, `JPEG`, `GIF`, `WebP`, `BMP`, `ICO`, `TGA` ve `PNM` çözme desteği.

## 4. Faz 15D — Önyüklenebilir UEFI Live ISO ve `ARTAN_LIVE` RAM-Disk
- **`scripts/IsoImageBuilder.cs` & `scripts/build.ps1 -Iso`:** Saf C# ECMA-119 ISO9660 + El Torito UEFI (`0xEF`) önyüklenebilir ISO oluşturucu (`build\artan-os.iso`).
- **`BootInfo` v3 Canlı RAM-Disk (`boot/src/main.rs`, `ahci.rs`, `fs/mod.rs`):** Live ISO'dan önyüklendiğinde `ARTAN_LIVE` FAT imajı belleğe yüklenir; sistem üzerinde biçimlendirilmiş kalıcı disk yoksa yazılabilir bellek içi kök dosya sistemi olarak otomatik bağlanır.
- **VirtualBox 7.x Uyumluluğu:** COM1 UART sınırlı TX koruması ve `vmm.rs` içinde `IA32_EFER.NXE` algılaması (NX kapalı hipervizörlerde bit-63 `#PF (RSVD)` koruması).
