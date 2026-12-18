# Faz 7C — 2 Kipli Artan Başlatıcı, Dockbar, Duvar Kağıdı ve Aydınlık/Koyu Tema

Bu belge, **Artan UI** masaüstü ortamının **2 kipli Artan Başlatıcısını (`start_menu.rs`)**, sürükle-bırak sıralamalı **Dockbar & Panel sistemini (`panel.rs`)**, canlı **Aydınlık / Koyu Tema** motorunu (`theme.rs`), **Ayarlar (`apps/artan_settings`)** uygulamasını ve donanımsal güç geçiş ekranlarını açıklar.

## 1. Aydınlık ve Koyu Tema Sistemi (`kernel/src/ui/theme.rs`)

- **`ThemeMode::Dark` (*Artan UI Dark*):** Koyu füme buzlu cam paneller/pencereler, kobalt mavi vurgu (`#1F6FEB`) ve gece aurorası prosedürel arka planı.
- **`ThemeMode::Light` (*Artan UI Light*):** Sütlü buzlu cam (*frosted milk-glass*) paneller/pencereler, safir mavi vurgu (`#0969DA`), porselen iç yüzeyler (`#FAFCFF`) ve yüksek kontrastlı metinler.
- **Canlı Geçiş:** Tema değiştiğinde tüm yerel yüzeyler, Ring 3 `.artapp` pencereleri (`WIN_EVENT_THEME_CHANGED`), Kilit/Hoş Geldiniz ekranları ve terminal renkleri anında güncellenir.

## 2. 2 Kipli Artan Başlat Menüsü / Başlatıcı (`kernel/src/ui/start_menu.rs`)

Hem yerleşik hem de dinamik keşfedilen tüm `.artapp` uygulamalarını sunan çok kipli başlatıcı:

- **İki Açılış Kipi:**
  - **Panel Kipi (`panel`):** Aktif panel konumuna hizalı kompakt buzlu cam başlatıcı.
  - **Tam Ekran Kipi (`fullscreen`):** Tüm ekranı kaplayan buzlu cam perde üzerinde geniş uygulama alanı.
- **Görünüm, Sıralama ve Simge Boyutları:**
  - **Görünüm:** `Liste` (`list`) ve `Izgara` (`grid`) görünümleri.
  - **Sıralama:** `A–Z Alfabetik` (`alphabet` — Türkçe `tr-TR` için noktalı `İ` gruplaması dahil) ve `Düz Liste` (`flat`).
  - **Simge Boyutu:** `Küçük` (`small`), `Orta` (`medium`) ve `Büyük` (`large`).
- **Arama, Kaydırma ve Alt Çubuk:** Gömülü büyüteç simgeli canlı arama kutusu, fare tekerleği / klavye / kaydırma çubuğu (`Compositor::set_clip` kırpmalı), aktif kullanıcı oturum çubuğu ve **Kilitle / Oturumu Kapat / Yeniden Başlat / Sistemi Kapat** güç kontrolleri.
- **Güç Geçiş Ekranları (`kernel/src/arch/power.rs` + `boot_splash.rs`):** Kapatma ve Yeniden Başlatma sırasında açık pencere durumları kaydedilir, VFS diske eşitlenir (`fs::sync`), sade tam ekran **`Kapatılıyor...`** / **`Yeniden başlatılıyor...`** dönen halka ekranı gösterilir ve ACPI/donanım güç işlemi tamamlanır.

## 3. Paneller, Sürükle-Bırak Dockbar ve Ayarlar (`panel.rs`, `apps/artan_settings/`)

- **Panel Seçenekleri:** 3 panel düzeni (`top`, `bottom`, `both`), açılıp kapatılabilen **Yüzen Panel (`panel_floating`)**, Dockbar gösterim kipi (`icon_only` / `icon_title`), genişlik kipi (`full` / `content`) ve hizalama (`left` / `center` / `right`).
- **Dockbar Sürükle-Bırak Sıralama:** Hem sabitlenmiş simgeler hem de açık uygulama pencereleri fareyle sağa/sola (`6 px` sürükleme eşiği, yükseltilmiş sürükleme önizlemesi, bırakma yuvası ve `Esc`/sağ tık iptali ile) yeniden sıralanabilir; yeni sıra kullanıcı bazlı `dock_order` anahtarıyla kalıcı kaydedilir.
- **Ayarlar (`apps/artan_settings`):** İzole Ring 3 `.artapp` olarak çalışan 3 sekmeli (**Görünüm**, **Efektler FX**, **Sistem**) ayar penceresi.

## 4. Kalıcı Kullanıcı Profili (`desktop.cfg` ve `constants.rs`)

Tüm görünüm, panel, Dockbar, Başlatıcı ve yüzey bazlı efekt tercihleri kullanıcı profilinde (`/Artan/Users/<user>/desktop.cfg` veya `/Data/System/desktop.cfg`) `kernel/src/ui/constants.rs` (`PANEL.*`, `LAUNCHER.*`, `THEME.*`, `CFG_KEY.*`) sabitleriyle saklanır:

```ini
panel_mode=both
panel_floating=true
dock_mode=icon_only
dock_width=full
dock_align=center
dock_order=artan.filemanager,artan.terminal,artan.settings,artan.devices
theme_mode=dark
launcher_mode=panel
launcher_view=list
launcher_sort=alphabet
launcher_icon_size=medium
fx_panel_blur=8
fx_panel_alpha=186
fx_window_blur=10
fx_window_alpha=220
fx_launcher_blur=12
fx_launcher_alpha=210
wallpaper=/System/ui/Wallpapers/wallpaper_05.jpg
```

## 5. Kabuk Komutları (`kernel/src/shell.rs`)

- `theme [dark | light | toggle]`
- `panel <top|bottom|both | float [on|off] | dock <icon|title> | dockwidth <full|content> | dockalign <left|center|right>>`
- `start [open|close | panel|fullscreen | list|grid | alphabet|flat | small|medium|large]`
- `open settings` | `shutdown` | `reboot`
