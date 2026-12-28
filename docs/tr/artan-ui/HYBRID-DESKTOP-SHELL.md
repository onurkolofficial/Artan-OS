# Hibrit Masaüstü Kabuk Mimarisi (`desktop.artapp` & `shell.artapp`)

Bu belge, Artan OS'te **Ring 0 Kompozitör + İki İzole Ring 3 Sistem Kabuğu** (*Hibrit Model*) mimarisini, Layer-Shell protokolünü (`SYS_SHELL_OP = 52`), `ShellRegion` gerçek buzlu cam bulanıklığı sözleşmesini, durum kapsülü gizlilik/aygıt göstergelerini, Layer 5 `Fn+` OSD katmanını, `[SVC]` korumasını ve çift **Shell Watchdog** kurtarma sistemini açıklar.

## 1. Katman Ayrımı (Hibrit Model)

- **Ring 0 Çekirdek Katmanı (Yüksek Hız & Güvenlik):**
  - `compositor.rs` & `effects.rs`: Canlı buzlu cam bulanıklığı (*blur*), yumuşak gölgeler, `scene_cache` O(1) imleç hızlandırması ve alt-dikdörtgen (*subrect*) kırpmalı `ARGB32` birleştirme.
  - `window.rs`, `snap_flyout.rs`, `task_switcher.rs`, `context_menu.rs`, `dialog.rs`: SHM pencere yaşam döngüsü, 8 yönlü boyutlandırma, çalışma alanları (`1–4`), hem standart hem **CSD (`HIDE_TITLEBAR`)** pencerelerde çalışan **Snap Layouts Flyout**, `40px` kenarlıklı SVG bağlam menüleri ve `Alt+Tab`.
  - **Katman 5 (`Layer 5`) Sistem OSD & İpuçları (`osd.rs`, `tooltip.rs`):** `Fn+` / medya kısayollarıyla tetiklenen buzlu cam **Ses Seviyesi / Sessiz / Parlaklık OSD** kapsülü ve pencere düğmelerinde gecikmeli ipucu balonları.
  - `boot_splash.rs` & `lock_screen.rs`: Güvenilir önyükleme, kurtarma ve kilit/oturum katmanı.
- **Ring 3 Kabuk 1 — Masaüstü Çalışma Alanı (`/System/Apps/desktop.artapp`, `artan.desktop`, Katman 1):**
  - `LAYER_BACKGROUND` şeffaf `ARGB32` yüzeyinde `.artcut` + `/Desktop` O(1) eşitlemesi, çoklu **Marquee** seçim, grup simge sürükleme, **`F2`** simge üzerinde anında yeniden adlandırma, `Ctrl+C` / `Ctrl+X` (`FILE_CUT`) / `Ctrl+V` / `Ctrl+A` / `Delete` kısayolları.
  - **Uygulamalar Arası ve Klasör İçi Sürükle-Bırak (DnD):** Masaüstü ile Dosya Yöneticisi arasında çift yönlü dosya sürükleme, simgeyi doğrudan klasör içine bırakma ve Başlatıcı'dan masaüstüne sürükleyerek `.artcut` kısayolu oluşturma.
  - **Masaüstü Bağlam Menüsü:** `Yeni Klasör`, `Yeni Metin Dosyası` | `Yapıştır` (panoda dosya yoksa devre dışı) | `Simge Boyutu`, `Görünüm`, `Panel (Üst / Alt / Çift)` | `Terminalde Aç`; masaüstü dosya/kısayol sağ tıkında `Aç`, `Yönetici Olarak Çalıştır`, pano duyarlı `Kes`/`Kopyala`/`Yapıştır`, `Yeniden Adlandır`, `Sil` ve Katman 5 Özellikler/POSIX diyaloğunu açan **`Özellikler`** (`shell_cmd::PROPERTIES_SELECTED`).
- **Ring 3 Kabuk 2 — Panel, Dock, Başlatıcı & Açılır Paneller (`/System/Apps/shell.artapp`, `artan.shell`, Katman 3–4):**
  - **Üst/Alt/Çift Panel & Durum Kapsülü:** Dinamik **Ses / Kulaklık (`Headphones`) / Hoparlör / Sessiz**, **Mikrofon** aktiflik noktası, **Kamera** canlı gizlilik göstergesi, Wi-Fi sinyal gücü, Batarya/şarj durumu simgeleri, sistem tepsisi (*tray*) ve öğeler üzerinde gecikmeli **Tooltip** ipuçları (`shell_svc.rs` içinde `subtract_rect` ayrık-birleşim çizimi ile çift katmanlı beyaz gölge sorunu giderilmiştir).
  - **Yüzen Dockbar:** Yatay sürükle-sırala, aynı uygulamanın birden fazla penceresini tek simgede gruplama ve yan yana canlı pencere önizlemesi, çalışma alanı kapsülü, yalnızca simge veya başlıklı simge görünümü.
  - **2 Kipli Başlatıcı & Spotlight:** Panel ve tam ekran kipleri (boş alana tıklayınca kapanır), büyütülmüş `A --`, `B --` harf başlıklarıyla alfabetik **A-Z Liste**, **uygulama sağ tık bağlam menüsü** (*Aç*, *Yönetici Olarak Aç*, sistem kritik olmayanlarda *Uygulamayı Kaldır* ve tek pencereli Sistem Ayarları `AppDetail` sayfasını doğrudan açan *Özellikler*), altta tek **Güç** düğmesiyle yukarı doğru açılan **Katman 4 bulanık çekirdek `ContextMenu`** (`open_above_anchor`, arkadaki yazı sızması yok) ve saf tam sayılı **Spotlight** arama (`256*4` + VFS dosya araması).
  - **Özelleştirilebilir Hızlı Ayarlar (10 Karo + Alt Menüler):** 1/2/3 sütun veya tam yükseklik düzeni; Wi-Fi, Bluetooth, Ekran, Güç ve yeni **Ses & Mikser (`Audio & Mixer`)** alt menüsü (`SYS|` sistem satırları + `MX|` 8 kanallı uygulama bazlı ses mikseri kaydırıcıları, Kulaklık/Hoparlör çıkış seçimi ve Mikrofon sessiz/seviye kontrolü).
  - **Takvim & Bildirim Merkezi:** Uygulama bazlı bildirim politikasıyla (`/Data/System/notifications.cfg`) denetlenen canlı Toast şeritleri, Rahatsız Etme (*DND*) kipi ve `SYS_SHELL_OP (SET_REGIONS)` ile yalnızca etkin `ShellRegion` dikdörtgenlerine uygulanan sıfır israflı buzlu cam bulanıklığı.

## 2. Layer-Shell Protokolü (`SYS_SHELL_OP = 52`)

- **Yetki Kapısı:** Yalnızca `AppCapabilities::SYSTEM_SHELL` yetkili resmî `/System/Apps/desktop.artapp` ve `/System/Apps/shell.artapp` paketleri katman yüzeyi açabilir.
- **İşlemler (`shell_op`):** `GET_WORK_AREA`, `GET_ACTIVE_USER`, `OPEN_PATH`, `OPEN_DESKTOP_MENU`, `REGISTER_DESKTOP`, `GET_DESKTOP_GEN`, `LIST_INSTALLED_APPS`, `TRIGGER_ACTION`, `LIST_WINDOWS`, `CONTROL_WINDOW`, `GET_SHELL_STATE` (`SYS|` + `MX|` mikser satırları dâhil), `SET_REGIONS`, `SHELL_MUTATE`, `SEARCH_FILES`, `REGISTER_SHELL`, `TRAY_REGISTER`, `HIT_TEST_WINDOW`.
- **Olaylar:** `win_event::WORK_AREA_CHANGED (15)`, `win_event::SHELL_CMD (16)` (`TOGGLE_START_MENU`, `TOGGLE_CALENDAR`, `TOGGLE_QUICK_SETTINGS`, `TOGGLE_NOTIFICATIONS`, `DISMISS_OVERLAYS`, `STATE_CHANGED`, `PROPERTIES_SELECTED`, `SIMULATE_CRASH`) ve `win_event::OPEN_ARGS` (tek pencereli uygulama derin bağlantısı).

## 3. Hizmet Koruması (`[SVC]`), Çift Watchdog & Yönetim

- Hem `artan.desktop` hem `artan.shell`, `kill` / `SYS_KILL_TASK` çağrılarına karşı kilitlidir (`SYSCALL_ERR_PROTECTED` + uyarı toast'ı + Sistem İzleyici koruma diyaloğu).
- Herhangi biri beklenmedik biçimde çökerse çekirdek ve tüm açık pencereler çalışmaya devam eder; ilgili **Shell Watchdog** ~150 ms içinde otomatik kurtarma yapar (10 sn'de en fazla 5 kurtarma hız sınırı). Hizmet kullanıcı tarafından durdurulduğunda eski çekirdek paneli açılmaz.
- Yönetim: **Sistem İzleyici -> Hizmetler** (`Başlat / Durdur / Yeniden Başlat`), `service <list|start|stop|restart> artan.desktop|artan.shell` ve `shell [desktop|panel] <status|start|stop|restart|crash-test>`.
