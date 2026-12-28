# Artan OS — Geliştirme Yol Haritası (`1.0.0.2701+`)

Bu sıfırlanmış yol haritası tamamlanan temeli (`1.0.0.2701`) özetler ve **Artan OS** için seçili aktif geliştirme adımlarını listeler.

## Tamamlanan Temel (Faz 0–22)

| Alan | Özet |
| :--- | :--- |
| **Çekirdek ve SMP** | Özel UEFI bootloader (`artan-boot`), 64-bit `#![no_std]` Rust çekirdek, APIC/IOAPIC/HPET, çok çekirdekli SMP, Ring 3 ELF64 yalıtımı, ASLR, `W^X`, 4 KiB yığın koruma sayfaları, **57 sistem çağrısı**, tuzlanmış `PBKDF2-HMAC-SHA256` kullanıcı parolaları ve çekirdek başına `with_system_write`. |
| **Depolama ve Çoklu FS** | AHCI SATA (`192 MiB` Hibrit UEFI + Yerel Günlüklü **AFS**), PCIe NVMe, Legacy ATA/IDE, UEFI Live ISO (`ARTAN_LIVE`), parçalı `SYS_FS_OP`, R/W **FAT12/16/32**, R/O **NTFS 3.x**, R/W **ext4** ve POSIX izinleri. |
| **Ağ ve Kriptografi** | Durumlu TCP, DNS, DHCP, VirtIO-Net/e1000/RTL81xx, saf Rust SHA-256/512, ChaCha20-Poly1305, AES-128-GCM, X25519, **TLS 1.3 HTTPS**, SNTP ve **Ed25519** imzalama. |
| **`.artdrv` Sürücü Mimarisi** | Ring 3 `.artdrv` sürücü kapsayıcısı ve `libartan-drv` SDK; **11 sistem sürücüsü** (Ağ, USB xHCI/HID, HDA Ses + jak/mikrofon DMA, **Kamera `camera_uvc.artdrv`**, Ekran, GPU, Bluetooth, Batarya, Telemetri), **1 3. parti sürücü** (12 `.artdrv`) ve `[SVC]` koruması. |
| **Hibrit Kabuk ve Artan UI** | Ring 0 ve Ring 3 arasında tek kaynaklı **37 modüllü `artan-ui`** çerçevesi (`Checkbox`, `RadioButton`, `SplitPane`, kaydırılabilir/klavyeli `SelectBox`, klavyeli `ContextMenuState`, 64 seviyeli birleşik Geri Al/sözcük kaydırma/kelime atlamalı `TextBox`, `Sidebar` Card/Dock çizgisel SVG simgeleri, `SubPage`, `OptionList`, `Breadcrumb`, `Tooltip`, `Spinner`, `StackedBar`, Layer 5 `Fn+` OSD, devre dışı öğeli ve gerçek bulanıklıklı `40px` cam menü/dropdown'lar, 99+ `IconId`), izole **`desktop.artapp`** (`F2` adlandırma, DnD) + **`shell.artapp`** (Katman 4 bulanık Başlatıcı Güç menüsü, uygulama bağlam menüsü) + Watchdog kurtarma, Katman 5 **Özellikler ve POSIX İzinleri** diyaloğu (`Genel | İzinler`, Yolu Kopyala, `Uygula -> Tamam`), uygulama bazlı bildirim engelleme, `AdminAuthMode` (`Parola` / `Yalnızca Onay`), modülerleştirilmiş tek pencereli `Ayarlar` ve `Sistem İzleyici` (`OPEN_ARGS`, görev başına CPU%/Bellek%), 5 ağırlıklı **Artan Sans** font, %100 TR/EN `.artloc` eşitliği (1.515 anahtar), Duraklat/Durdur destekli gerçek MP3/Ogg Vorbis + 8 kanallı mikser ve **21 `.artapp` uygulaması** (`"Artan "` öneksiz sade adlar, `Artan UI Showcase` korundu). |

---

## Aktif Yol Haritası

### Aşama A — Artan UI Kit Yenilemesi, Ayarlar, 44px Bağlam Menüleri, Hızlı Ayarlar ve Performans ✅
- [x] **UI Kit Düzenlemesi ve Yeni Bileşenler (`artan-ui/src/kit/`):** `category_card` -> `tile` ve `settingrow` -> `option_row` yeniden adlandırmaları; yeniden kullanılabilir **`GridView`**, **`Slider`**, **`ColorPicker`** ve piksel boyutlu `draw_text_px`.
- [x] **Her Yerde 44px Bağlam Menüleri:** Masaüstü, Panel, Dockbar, Pencere Başlık Çubuğu ve uygulama içi özel menülerde (`Dosya Yöneticisi`, `Terminal`, `Not Defteri`) simgeli `44px` satır standardı.
- [x] **Hızlı Ayarlar Kapsülü ve Alt Menüler:** Daha büyük `18px` canlı tepkili simgeler (Wi-Fi sinyali, ses kademeleri, dinamik pil doluluğu ve şarj simgesi) + daha kompakt `13px` yazı; kısa tıklamada satır içi alt menü (Wi-Fi, Bluetooth, Güç), uzun basmada (`420ms`) doğrudan aç/kapat.
- [x] **Ayarlar (Gerçek Buzlu Cam):** Pencere saydamlık/bulanıklık geçirgenliği düzeltmesi (`Color::TRANSPARENT`), gerçek duvar kağıdı küçük resimli **`GridView`** ana sayfa/görünüm sekmeleri, `Slider`, `SegmentedControl` ve canlı **`ColorPicker`** vurgu renkleri.
- [x] **Pürüzsüz Resim/Simge Ölçekleme ve Donmasız Ekran Görüntüsü:** Premultiplied-alpha çift doğrusal/bikübik ölçekleme; hızlı Sabit-Huffman LZ77 DEFLATE PNG kodlayıcı + arka plan çekirdek iş parçacığı ile 2–3 saniyelik donmanın tamamen giderilmesi.

### Aşama B — Sistem Eksikleri (Sistem Tepsisi, Yerel Diyaloglar, F11 Tam Ekran ve Oyun Desteği) ✅
- [x] **Panel Sistem Tepsisi API'si (`SYS_SHELL_OP`):** Uygulamaların Hızlı Ayarlar kapsülünün yanında kendi tepsi simgelerini kaydedip tıklama olaylarını yakalaması.
- [x] **Birleşik Ring 3 Sistem Diyalogları (`SYS_DIALOG = 53`):** Asenkron (`WIN_EVENT_DIALOG_RESULT`) Dosya Aç/Farklı Kaydet, Silme Onayı, Hata/Bilgi, **Yönetici Olarak Çalıştır (UAC)** parola doğrulama ve **Sistem Renk Seçici** diyalogları (`Not Defteri`, `Fotoğraflar`, `Dosya Yöneticisi` entegrasyonu).
- [x] **F11 Tam Ekran Uygulama Sistemi:** Panelleri, Dockbar'ı ve CSD başlık çubuğunu gizleyerek kenardan kenara tam ekran (`Fotoğraflar`, `Video`, oyunlar) ve ikinci `F11` ile temiz geri dönüş.
- [x] **Oyun Desteği Temeli (`SYS_INPUT_POLL = 54`):** Düşük gecikmeli 128-bit ham tuş durum maskesi, göreli fare deltaları ve odak-kısıtlı Fare Kilidi (*Pointer Lock*, `Esc`/`Alt+Tab` ile çıkış).

### Faz 23 — Masaüstü Üretkenlik, Çoklu Ses/Medya ve Kişiselleştirme
- [x] **23A — Çöp Kutusu, Gelişmiş Dosya Yöneticisi ve Akıllı Terminal:** Kullanıcı başına `/Artan/Users/<kullanici>/.Trash` (masaüstü simgesi, geri yükleme, boşaltma); Dosya Yöneticisi klasör içi arama ve `GridView` küçük resimler; Terminal POSIX borulama/yönlendirme (`|`, `>`, `>>`), `Tab` otomatik tamamlama ve kalıcı komut geçmişi (`/Data/Apps/artan.terminal/history.txt`).
- [x] **23B — Gerçek MP3 / Ogg Vorbis Çözücüleri, Çoklu Ses Mikseri, Mikrofon ve Kamera:** Saf tamsayı sabit noktalı çalınabilir `.mp3` ve `.ogg` Vorbis çözücüleri; uygulama bazlı ses düzeyli yazılım PCM mikseri; Intel HDA kulaklık/mikrofon jak algılama ve Hızlı Ayarlar / Ayarlar entegrasyonu; `capture.artapp` mikrofon/ses kaydı; modüler **`camera_uvc.artdrv`** sürücüsü ve **`camera.artapp`** kamera uygulaması.
- **23C — Tema Stüdyosu (`.arttheme`), Özel Vurgu Renkleri ve VirtIO-GPU 2D `.artdrv`:** Paylaşılabilir `.arttheme` paketleri, zamanlı duvar kağıdı slayt gösterisi ve donanım imleçli VirtIO-GPU 2D (`1AF4:1050`) `.artdrv` sürücüsü.

### Faz 24A — TLS 1.3 Tam X.509 Kök CA Zinciri Doğrulama, IPv6 ve Ağ Yöneticisi Arayüzü ✅
- [x] Gömülü Kök CA deposu (`/System/Security/roots.ca` — 24 genel WebPKI Kök CA) üzerinde saf Rust **`SHA-384`**, **`RSA-PSS` / `PKCS#1 v1.5`** ve **`ECDSA P-256`** X.509v3 zinciri, RFC 6125 SAN alan adı/joker karakter, UTC geçerlilik ve RFC 8446 §4.4.3 `CertificateVerify` doğrulaması.
- [x] Saf Rust **IPv6 (`NDP/SLAAC` + `ICMPv6` + `ping6` + çift yığınlı DNS `AAAA`)** yığını ve Sistem Ayarları Ağ Yöneticisi (`IPv6`, `NDP` komşu tablosu, `TLS Sertifikaları ve Kök CA` alt sayfası).

### Faz 25 — Gerçek Çok Çekirdekli SMP Zamanlayıcı, USB Depolama ve Güvenlik ✅
- [x] **25A — Gerçek Çok Çekirdekli AP Zamanlayıcı ve Donanım Güvenlik Sertleştirme:** Çekirdek başına çalışma kuyrukları (*per-CPU runqueues*), iş çalma (*work stealing*) ve `TASK_STACK_BUSY` güvenli yığın devri ile Ring 3/0 görevlerinin tüm AP çekirdeklerinde paralel çalışması; `CR4.SMEP`/`SMAP` (`UserAccessGuard`) + `FSGSBASE` + `IA32_KERNEL_GS_BASE`; `/Data/System/permissions.cfg` destekli etkileşimli Layer 5 **Çalışma Zamanı İzin Onay Diyalogları** (`perm` komutu); isteğe bağlı `PBKDF2-HMAC-SHA256` + `ChaCha20-Poly1305` **Şifreli AFS Kullanıcı Kasası** (`/Artan/Users/<kullanici>/Vault/*`, `vault` komutu, oturum kilidinde bellek sıfırlama).
- [x] **25B — Tak-Çalıştır USB Depolama (BOT/SCSI) ve Gerçek ACPI AML Telemetrisi:** `usb_xhci.artdrv` üzerinden Bulk-Only Transport + SCSI (`INQUIRY`, `READ CAPACITY(10)`, `READ(10)`, `WRITE(10)`, `SYNCHRONIZE CACHE(10)`), sıcak çıkarma sırasında temiz `Disable Slot`/DMA geri kazanımı, `/Volumes/<etiket>` (`/Volumes/USB*`) otomatik sıcak bağlama, güvenli çıkar (`eject` komutu ve Dosya Yöneticisi bağlam menüsü), USB Ses (UAC) / USB Video (UVC) sınıf keşfi ve gerçek **ACPI AML** (`DSDT`/`SSDT`/`ECDT`) `_BIF`/`_BST`/`_PSR`/`_TMP`/`_CRT` ayrıştırıcısı (`acpi`, `thermal`, `power` komutları).

### Aşama C — Eşzamansız Dosya İşlemleri, GPS/Konum Hizmetleri ve Güvenlik/UX Sertleştirme ✅
- [x] **Hibrit Eşzamansız Dosya İşlemleri (`fileops.rs`, `SYS_FS_OP`, `shell.artapp`):** Eşzamanlı Kopyala/Taşı/Çöp/Sil işlemleri için kesilebilir çekirdek işçisi, panel ilerleme halkası, yüzen buzlu cam iş kartları (`Duraklat`/`Sürdür`/`İptal`/`Kapat`), başlangıç/bitiş bildirimleri, açık VFS hata yayılımı ve Kasa içi/dışı AEAD tutarlılığı.
- [x] **GPS / GNSS ve Konum Hizmetleri (`location.rs`, `SYS_LOCATION_OP = 57`):** Saf tam sayılı NMEA-0183 (`COM2`/`COM3`) ve simüle şehir önayar sağlayıcısı, uygulama bazlı gizlilik denetimi (`/Data/System/location_perms.cfg`), `SYS_SYS_CONFIG` koordinat gizleme, Sistem Ayarları **Konum** sayfası, Hızlı Ayarlar karosu ve panel konum simgesi.
- [x] **Panel Saati ve Kapsül Özelleştirmesi:** `date_fmt`, `time_fmt` (`12s`/`24s`) ve `clock_show_seconds` için canlı panel senkronizasyonu, yapılandırılabilir kapsül anahtarları (`panel_show_kbd`, `panel_show_battery_pct`), tam yerelleştirilmiş Tarih/Saat geri bildirimleri ve sadeleştirilmiş Güç ayarları.
- [x] **Güvenlik, Kurtarma, Girdi ve Uygulama Sertleştirmesi:** Eski özetleri otomatik yükselten tuzlanmış `PBKDF2-HMAC-SHA256` kullanıcı kimlik doğrulaması, SMP-güvenli çekirdek başına `with_system_write`, sistem çağrısı yetki/gizli-dosya/kamera/yükleyici korumaları, kabuk parola günlüğü maskeleme, AFS destekli Kurtarma `fsck`, Ring 0 → Ring 3 klavye değiştirici aktarımı (`TextInput`/`TextBox` `Shift` seçimi), küresel kısayollar (`Alt+F4`, `Super`, `Super+L`, `Super+D`, `Ctrl+L`, `PageUp`/`PageDown`, `Tab` tuşunun uygulamalara bırakılması), kaydırılabilir Bildirim Merkezi, Dosya Yöneticisi LRU küçük resim önbelleği, Yükleyici Gözat/`onDrop` ve Kamera/Fotoğraflar/Medya düzeltmeleri.
- [x] **Artan UI Kit Olgunlaştırma, Çekirdek Uygulama Yükseltmeleri, Ayarlar Modülerleştirme ve Tam Yerelleştirme:** `Checkbox`, `RadioButton`, `SplitPane`, kaydırılabilir/klavyeli `SelectBox`, klavyeli `ContextMenuState` ve 64 seviyeli birleşik Geri Al / `word_wrap` / `Ctrl+Sol/Sağ` / `find_prev` / `case_sensitive` destekli `TextBox` eklendi; `win_flags::CONFIRM_CLOSE` + `onCloseRequest` kapanış koruması ve çekirdek `audio_op::{STOP, SET_PAUSE, PLAY_STATE}` bağlandı; **Not Defteri**, **Terminal**, **Medya Oynatıcı**, **Arşiv Yöneticisi**, **Saat** (1 dk / `Shift` 5 dk + canlı sistem tepsisi simgesi), **Donanım Yöneticisi** (`.artdrv` Başlat/Durdur/Yeniden Başlat destekli 5. `Sürücüler` sekmesi) ve **Artan UI Showcase** yükseltildi; **Sistem Ayarları** (`pages/{mod,network,devices,personalize,locale_input,system,render}.rs`) modülerleştirilip alan bazlı `refresh_hw_status_for_cmd` eklendi; çekirdek arayüzü ve tüm uygulamalarda **%100 TR/EN `.artloc` anahtar ve yer tutucu eşitliği (1.515 anahtar)** sağlandı.

### Aşama D — Standart Artan MVC Uygulama Mimarisi (`ViewTree` + `getById`) ✅
- [x] **Faz 1 — SDK ve Artan UI MVC Çekirdeği (`artan-ui` + `sdk/libartan-ui`):** Derleme zamanı `ui_id` / `artan_ids!`, hem `getById("view_id")` hem `getById(id::VIEW_ID)` destekli birleşik `ViewTree`, otomatik `Tab`/`Shift+Tab` odak dolaşımı, `AppRouter<Route>` ve ortak Ring 3 düzen şablonları (`CsdToolbarLayout`, `TabWorkspaceLayout`, `SidebarDetailLayout`, `SplitWorkspaceLayout`).
- [x] **Faz 2 — Referans Pilot Dönüşümleri:** `Hesap Makinesi` ve `Not Defteri` uygulamalarının `src/{main,app,id}.rs` + `src/{data,models,controllers,layouts,views}/` altında sıfırdan temiz MVC olarak yeniden yazılması.
- [x] **Faz 3 — Çekirdek Sistem Uygulamaları:** `Dosya Yöneticisi`, `Sistem İzleyici` ve `Sistem Ayarları` için temiz MVC geçişi (`ViewTree::getById`, `artan_ids!` ve `AppRouter`).
- [x] **Faz 4 — Üretkenlik, Medya ve Kabuk Hizalaması:** Kalan grafik uygulamalar (`Arşiv`, `Saat`, `Terminal`, `Donanım`, `Yükleyici`, `UIKit`, `Medya`, `Fotoğraflar`, `Video`, `Yakalama`, `Kamera`) ve hibrit kabuk (`Masaüstü`, `Kabuk`) katman hizalaması.
- [x] **Faz 5 — Proje Şablonu ve Dokümantasyon:** `scripts/new-app.py` MVC uygulama üreticisi ve çift dilli SDK MVC mimari rehberi.

### Faz 26A — Artan Betik Motoru (`.artsc`) ve Zamanlanmış Görev Yöneticisi (`artand`) ✅
- [x] Saf Rust `#![no_std]` **`.artsc`** betik yorumlayıcısı (`kernel/src/script.rs`: değişkenler, güvenli `$((...))` tamsayı aritmetiği, `$(komut)` yakalama, `if`/`elif`/`else`/`end`, `while`, `for`, `fn`/`return`/`exit`, `&&`/`||`/`;`, adım/derinlik koruması, önyükleme öz-testi), sistem betikleri (`/System/Scripts/{listdir,sysinfo,hello,cleanup_temp}.artsc`), bağımsız `apps/artan_crashtest` (eski `apps/artan_cli` temizlendi), çift tıklamada doğrudan Terminal çalıştırma + sağ tık **Düzenle** (Not Defteri).
- [x] Kesilebilir arka plan komut/betik çalıştırıcısı (`kernel/src/task/jobs.rs`: `&`, `bg`, `jobs`, `joblog`, `jobkill` ve canlı Terminal bildirimi) ile Sistem İzleyici Hizmetler sekmesine entegre korumalı **`artand`** (`artan.svc.artand`) zamanlanmış görev servisi (`/Data/System/artand.cfg`, `@boot`, `@every`, 5 alanlı RTC cron).

### Faz 26B — Artan Software Studio (`studio.artapp` — Yerel Artan OS Geliştirme Ortamı)
- Faz 26A'daki terminal, arka plan komut çalıştırma ve `.artsc` derleme/otomasyon betikleri ile Aşama D standart Artan MVC SDK temeli üzerine kurulur.
- Artan OS içinde doğrudan 4 yerel yazılım hedefini geliştirmek için kod editörü, proje sihirbazı ve tek tıkla derleme/çalıştırma ortamı sunar:
  1. **Arayüz Uygulamaları** (`.artapp` — Artan MVC + `ViewTree::getById` + Artan UI Kit)
  2. **Terminal / CLI Uygulamaları** (`.artapp` konsol araçları)
  3. **Sistem Sürücüleri** (`libartan-drv` ile `.artdrv` sürücüleri)
  4. **Arka Plan Hizmet Yazılımları** (`artand` ve Sistem İzleyici entegre servisler)

### Son Aşama (`15E`) — Grafik Artan OS Kurucu, OOBE ve Hibrit USB İmajı
- En son aşamada geliştirilecek: canlı ISO üzerinden GPT + AFS/FAT32 ESP kurulumu, ilk başlangıç OOBE sihirbazı ve hibrit GPT+ISO (`isohybrid`) gerçek donanım USB imajı.

---

## Belge Dizini

Kategorilere ayrılmış tüm belgeler için [`docs/README.md`](../README.md) dosyasına bakın (`build/`, `artan-ui/`, `kernel/`, `development/`, `sdk/`).
