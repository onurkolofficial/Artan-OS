# Faz 22 — Hibrit Masaüstü Kabuk Mimarisi (`desktop.artapp` & `shell.artapp`)

Bu belge, Artan OS'te **Ring 0 Kompozitör + İki İzole Ring 3 Sistem Kabuğu** (*Hibrit Model — Aşama A + Aşama B*) mimarisini, Layer-Shell protokolünü (`SYS_SHELL_OP = 52`), `ShellRegion` gerçek buzlu cam bulanıklığı sözleşmesini, `[SVC]` korumasını ve çift **Shell Watchdog** kurtarma sistemini açıklar.

## 1. Katman Ayrımı (Hibrit Model)

- **Ring 0 Çekirdek Katmanı (Yüksek Hız & Güvenlik):**
  - `compositor.rs` & `effects.rs`: Canlı buzlu cam bulanıklığı (*blur*), yumuşak gölgeler, `scene_cache` O(1) imleç hızlandırması ve alt-dikdörtgen (*subrect*) kırpmalı `ARGB32` birleştirme.
  - `window.rs`, `snap_flyout.rs`, `task_switcher.rs`, `context_menu.rs`, `dialog.rs`: SHM pencere yaşam döngüsü, 8 yönlü boyutlandırma, çalışma alanları (`1–4`), Snap Layouts ve `Alt+Tab`.
  - `boot_splash.rs` & `lock_screen.rs`: Güvenilir önyükleme, kurtarma ve kilit/oturum katmanı.
- **Ring 3 Kabuk 1 — Masaüstü Çalışma Alanı (`/System/Apps/desktop.artapp`, `artan.desktop`, Katman 1):**
  - `LAYER_BACKGROUND` şeffaf `ARGB32` yüzeyinde `.artcut` + `/Desktop` O(1) eşitlemesi, çoklu **Marquee** seçim, grup simge sürükleme, `Enter`/`Delete`/`Ctrl+A` ve yerel bağlam menüsü.
- **Ring 3 Kabuk 2 — Panel, Dock, Başlatıcı & Açılır Paneller (`/System/Apps/shell.artapp`, `artan.shell`, Katman 3–4):**
  - `LAYER_PANEL` yüzeyinde üst durum çubuğu, yüzen Dockbar (yatay sürükle-sırala, sabit/açık pencere birleşimi, çalışma alanı kapsülü), 2 kipli Başlatıcı + saf tam sayılı **Spotlight** arama (`256*4` + VFS dosya araması), Hızlı Ayarlar (2×3 kutucuk + canlı Ses/Parlaklık kaydırıcıları), Takvim ve Bildirim Merkezi / canlı Toast şeritleri.
  - `SYS_SHELL_OP (SET_REGIONS)` ile yalnızca etkin `ShellRegion` dikdörtgenlerini bildirir; Ring 0 kompozitör bu alanların altına gerçek buzlu cam bulanıklığı/gölge uygular ve yalnızca o alt dikdörtgenleri kopyalar (boş orta alan sıfır maliyetlidir).

## 2. Layer-Shell Protokolü (`SYS_SHELL_OP = 52`)

- **Yetki Kapısı:** Yalnızca `AppCapabilities::SYSTEM_SHELL` yetkili resmî `/System/Apps/desktop.artapp` ve `/System/Apps/shell.artapp` paketleri katman yüzeyi açabilir.
- **İşlemler (`shell_op`):** `GET_WORK_AREA`, `GET_ACTIVE_USER`, `OPEN_PATH`, `OPEN_DESKTOP_MENU`, `REGISTER_DESKTOP`, `GET_DESKTOP_GEN`, `LIST_INSTALLED_APPS`, `TRIGGER_ACTION`, `LIST_WINDOWS`, `CONTROL_WINDOW`, `GET_SHELL_STATE`, `SET_REGIONS`, `SHELL_MUTATE`, `SEARCH_FILES`, `REGISTER_SHELL`.
- **Olaylar:** `win_event::WORK_AREA_CHANGED (15)` ve `win_event::SHELL_CMD (16)` (`TOGGLE_START_MENU`, `TOGGLE_CALENDAR`, `TOGGLE_QUICK_SETTINGS`, `TOGGLE_NOTIFICATIONS`, `DISMISS_OVERLAYS`, `STATE_CHANGED`, `SIMULATE_CRASH`).

## 3. Hizmet Koruması (`[SVC]`), Çift Watchdog & Yönetim

- Hem `artan.desktop` hem `artan.shell`, `kill` / `SYS_KILL_TASK` çağrılarına karşı kilitlidir (`SYSCALL_ERR_PROTECTED` + uyarı toast'ı + Sistem İzleyici koruma diyaloğu).
- Herhangi biri beklenmedik biçimde çökerse çekirdek ve tüm açık pencereler çalışmaya devam eder; ilgili **Shell Watchdog** ~150 ms içinde otomatik kurtarma yapar (10 sn'de en fazla 5 kurtarma hız sınırı).
- Yönetim: **Sistem İzleyici -> Hizmetler** (`Başlat / Durdur / Yeniden Başlat`), `service <list|start|stop|restart> artan.desktop|artan.shell` ve `shell [desktop|panel] <status|start|stop|restart|crash-test>`.
