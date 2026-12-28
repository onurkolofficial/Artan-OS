# Artan UI Gelişmiş Bileşenleri, Özel Pencere Yönetimi (CSD), Yerel `.artapp` Ekosistemi ve MIME

## Genel Bakış

Artan OS'un Ring 3 uygulama ekosistemi (**Artan SDK `libartan`** + **Artan UI `libartan-ui`**); **İstemci Tarafı Pencere Dekorasyonu (CSD)**, **boş alandan pencere taşıma**, **dinamik fare imleçleri**, **8 formatlı görsel çözme**, **gerçek ses ve kamera alt sistemleri**, Ring 0 ve Ring 3 genelinde tek kaynaklı **birleşik 34 modüllü Artan UI kütüphanesi** (`artan-ui/`) ile **gerçek 2 geçişli Ring 3 cam menü bulanıklığı**, **18 grafik + 3 CLI = 21 yerleşik `.artapp` uygulaması** ve **sistem genelinde MIME dosya türü eşlemesi** üzerine kuruludur.

---

## Çekirdek Pencere Yönetimi, Sistem Çağrıları ve Artan UI (`libartan-ui`)

### Pencere, Medya ve Dosya Sistemi Çağrıları (`shared/src/lib.rs`)
- **`win_flags::HIDE_TITLEBAR (1 << 5)`:** Sistem başlık çubuğunu gizleyerek uygulamaların kendi özel başlık/sekme çubuğunu çizmesini sağlarken yuvarlatılmış buzlu cam çerçeveyi, 8 yönlü boyutlandırmayı, **CSD SnapFlyout** yaslama desteğini, Dockbar kapsülünü, canlı önizlemeyi ve `Alt+Tab` listesini korur.
- **`SYS_WIN_CTL (48)` (`win_ctl::*`):**
  - `BEGIN_DRAG (0)`: Uygulama içi özel başlık veya boş alandan (`DragRegionState`) yerel `WindowManager` sürükleme (`DragOperation::Move`), kenar/köşe **Snap Preview** ve büyütülmüş pencereyi aşağı çekerek küçültme işlevlerini başlatır.
  - `MINIMIZE (1)`, `TOGGLE_MAXIMIZE (2)`, `CLOSE (3)`, `TOGGLE_ALWAYS_ON_TOP (5)`, `OPEN_WINDOW_MENU (6)`: CSD pencerelerin yerel kontrolleri ve başlık sağ tık menüsü.
  - `SET_CURSOR (4)`: Çalışma zamanında dinamik imleç seçimi (`cursor_kind::ARROW`, `IBEAM`, `HAND`, `RESIZE_*`, `BUSY`).
- **`SYS_IMAGE_OP (49)` (`image_op::{PROBE, DECODE, DECODE_ANIM_FRAME}`):** Çekirdek `kernel/src/image/` 8 formatlı görsel motorunu (`PNG`, `JPEG`, animasyonlu `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`) tek yuvalı `AnimatedImage` önbelleğiyle Ring 3 uygulamalara açar.
- **`SYS_AUDIO_OP (47)` (Genişletilmiş Çok Kanallı Mikser & Mikrofon):** Ses dosyası oynatma (`WAV`, `FLAC`, saf tam sayılı sabit noktalı **`MP3` Layer III**, **`Ogg Vorbis I`**, `AIFF`, `AU`, `ARTAU`), 8 kanallı uygulama bazlı mikser (`GET_MIXER`, `SET_APP_VOL`), canlı çıkış yönlendirme (`SET_OUTPUT` — Otomatik / Hoparlör / Kulaklık), mikrofon kontrolü ve 16 kHz mono `.wav` yakalama (`SET_MIC`, `MIC_START`, `MIC_STOP`, `MIC_SAVE_WAV`, `GET_ENDPOINTS`).
- **`SYS_FS_OP (55)` (`fs_op::{STAT, RENAME, READ_RANGE, WRITE_CHUNK}`):** Büyük dosya parçalı okuma/yazma, meta veri sorgulama ve anında dosya/klasör yeniden adlandırma.
- **`SYS_CAMERA_OP (56)` (`camera_op::{STATUS, OPEN, CLOSE, GRAB_FRAME, CAPTURE_PHOTO, START_VIDEO, STOP_VIDEO, SET_CONFIG}`):** `AppCapabilities::CAMERA (1 << 15)` izniyle kamera akışı, fotoğraf (`PNG`) çekimi ve video (`AVI`) kaydı.
- **1080p SHM & Yuvarlatılmış CSD Kırpma:** `MAX_SHM_BYTES` 12 MiB ve yüzey sınırları `1920×1080`'dir; `Compositor::blit_argb_buffer_rounded` ile CSD pencereler yuvarlatılmış köşelerden taşmadan kırpılır.

### Tek Kaynaklı Birleşik Artan UI Çerçevesi (`artan-ui/`)
- Eski `kernel/src/ui/kit/` tamamen kaldırılmıştır; çekirdek kabuğu sistem katmanları **`kernel/src/ui/bridge.rs` (`KernelPainter`)** köprüsüyle, tüm Ring 3 `.artapp` uygulamaları ise **`sdk/libartan-ui` (`Canvas: UiPainter`)** ile aynı **`artan-ui`** kütüphanesini kullanır.
- **Ortak Çekirdek Modülleri (`artan-ui/src/`):** `color.rs` (`ThemeMode`, `Theme`, `Color`, `Rect`), `animation.rs` (`Easing`, `ScalarTween`, `RectTween`, `HoverTransition`), `icons.rs` (**98 semantik `IconId`** + tema uyumlu kenarlıklı **`draw_outline_icon`** SVG simge çizicisi), `state.rs` (`UiContext`, `UiState`, `MouseInput`).
- **34 Modüllü Ortak Bileşen Kiti (`artan-ui/src/kit/`):** `breadcrumb`, `button`, `card`, `colorpicker`, `contextmenu` (`40px` kenarlıklı simgeler, devre dışı öğeler, cam bulanıklığı), `dialog`, `gridview`, `imageview`, `label`, `layout`, `listview` (`44px`), `modal`, `option_list`, `option_row`, `osd` (Layer 5 `Fn+` Ses/Parlaklık), `progressbar`, `scrollview`, `segmented` (Ring 3 `UiState` ve Ring 0 `UiContext`), `selectbox` (cam bulanıklığı), `sidebar` (`Card` ve `Docked` SVG tarzı çizgisel simgeler), `slider`, `snapflyout`, `spinner`, `stackedbar`, `subpage`, `tabbar`, `tableview`, `textbox`, `textinput`, `textview`, `tile`, `toast`, `toggle`, `tooltip`. (Ayrıntılı tablo için bkz. [ARTAN-UI-TOOLKIT.md](ARTAN-UI-TOOLKIT.md).)
- **`CsdState`, `DragRegionState` & `TooltipState` (`sdk/libartan-ui/src/`):** Tek satırda başlık çubuğu veya çok sekmeli CSD pencere yönetimi, boş alandan sürükleme, pencere başlığında büyütme düğmesi üzerinde **SnapFlyout** entegrasyonu ve gecikmeli ipucu balonları.

---

## Günlük ve Medya `.artapp` Uygulamaları

*(Kullanıcıya görünen tüm uygulama adlarından `"Artan "` öneki kaldırılmıştır; yalnızca **`Artan UI Showcase`** korunmuştur.)*

| Uygulama | Paket Yolu | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| **Not Defteri** | `/System/Apps/notepad.artapp` | Çok sekmeli CSD başlık, satır numaraları, 32 seviyeli Geri Al/Yinele, Bul/Değiştir, modern `740×480` Aç/Farklı Kaydet modalları, DnD, TR/EN `.artloc` |
| **Fotoğraflar** | `/System/Apps/photos.artapp` | `SYS_IMAGE_OP` 8 format desteği (`PNG`/`JPEG`/animasyonlu `GIF`/`WebP`/`BMP`/`ICO`/`TGA`/`PNM`), yakınlaştırma/kaydırma, slayt gösterisi, tek tıkla **Duvar Kağıdı Yap** |
| **Kamera** | `/System/Apps/camera.artapp` | `SYS_CAMERA_OP` + `camera_uvc.artdrv` ile canlı önizleme, **Fotoğraf (`PNG`)** çekimi, **Video (`AVI`)** kaydı, çözünürlük/parlaklık/aynalama ayarları, durum kapsülünde canlı gizlilik göstergesi |
| **Ekran Yakalama** | `/System/Apps/capture.artapp` | Üst yüzer `620×54` araç çubuğu: 3 kip (**Fotoğraf PNG**, **Ekran Videosu AVI** + Mikrofon anahtarı, **Sesli Mikrofon WAV**), tam ekran veya bölge seçimi (`PrintScreen`) |
| **Saat** | `/System/Apps/clock.artapp` | 4 CSD sekmesi: saf tam sayılı analog kadran + 6 Dünya Saati, milisaniyeli turlu Kronometre, Geri Sayım Sayacı ve kalıcı sesli Alarmlar |
| **Video Oynatıcı** | `/System/Apps/video.artapp` | `SYS_VIDEO_OP` oynatıcı (`.avi`, `.mjpeg`, `.y4m`, `.artvid` oynatma + `.mp4`/`.mkv`/`.webm` üst veri), zaman çizelgesi arama çubuğu, kare-kare ilerleme, döngü |
| **Medya Oynatıcı** | `/System/Apps/media.artapp` | `SYS_AUDIO_OP` + Intel HDA/AC'97 DMA oynatıcı (`WAV`, `FLAC`, gerçek sabit noktalı **`MP3` Layer III** ve **`Ogg Vorbis I`**, `AIFF`, `AU`, `ARTAU` oynatma + 14 uzantı desteği), ekolayzer, ID3/Vorbis etiketleri, `/Music` çalma listesi |
| **Arşiv Yöneticisi** | `/System/Apps/archive.artapp` | Sıfır dış bağımlılıklı saf Rust `ustar` **TAR** ve **PKZIP** (`Stored` + tam RFC 1951 **DEFLATE** açıcı) gezgini, çıkarıcısı ve oluşturucusu |
| **Hesap Makinesi** | `/System/Apps/calculator.artapp` | Sistem uygulaması olarak taşınmış standart/bilimsel hesap makinesi |
| **Artan UI Showcase** | `/System/Apps/uikit.artapp` | Tüm Artan UI bileşenlerini, temalarını ve buzlu cam açılır menülerini sunan etkileşimli vitrin |

---

## Yenilenmiş Çekirdek Sistem Uygulamaları (Modern Artan UI)

- **Sistem Ayarları (`settings.artapp`):** Canlı **`OPEN_ARGS`** derin bağlantı (`--app <app_id>`) destekli **tek pencereli** uygulama; `SidebarStyle::Card` kenar çubuğu, iç içe **`SubPage`** alt ekranları, kutu içinde birleşik **`OptionList`** seçicileri ve **gecikmesiz anlık arayüz senkronizasyonu** (`SYS_SYS_CONFIG` bekleyen tüm `PENDING_*` değişikliklerini anında yansıtır):
  - **Bağlantılar:** Ayrı **Wi-Fi** (kayıtlı ağlar `OptionList` + Gelişmiş Wi-Fi & Donanım Bilgisi alt sayfaları), **Ethernet** (IPv6/NDP + TLS Sertifikaları ve Kök CA + Gelişmiş/Donanım alt sayfaları), **VPN** ve **Bluetooth** ("Bluetooth'u Aç" + Gelişmiş/Donanım alt sayfaları).
  - **Ekran ve Çoklu Monitör:** Monitöre göre çözünürlük algılama, `SelectBox` çözünürlük seçici, DPI ekran ölçekleme (`%100–%200`), çok ekran yansıtma/genişletme ve sürüklenebilir monitör yerleşimi, Gece Işığı ve parlaklık.
  - **Ses ve Mikser:** `OptionList` ses çıkış aygıtı seçimi (**Otomatik / Hoparlör / Kulaklık**), canlı jak algılama durumu, mikrofon ses seviyesi/sessiz ve **uygulama bazlı 8 kanallı ses mikseri** kaydırıcıları.
  - **Depolama:** Bağlı disk `SelectBox` seçici, eşzamansız `Spinner` + orantılı `StackedBar` kategori dağılım grafiği ve ayrı Depolama Bakımı alt sayfası.
  - **Görünüm, Kişiselleştirme ve Hızlı Ayarlar:** Duvar kağıdı seçici, dinamik vurgu rengi (`ColorPicker`), Artan Sans yazı tipi boyutu ölçeği, Başlatıcı Modu/Düzeni seçicileri ve Hızlı Ayarlar 1/2/3 sütun / tam yükseklik düzeni.
  - **Uygulamalar ve Bildirimler:** Canlı aramalı **Uygulamalar** listesi ve **Uygulama Detayı** alt sayfası (*Aç*, *İşlemi Durdur*, *Verileri Temizle*, *Önbelleği Temizle*, sistem kritik olmayanları *Kaldır*, uygulama bildirim anahtarı) + ayrı **Bildirimler** politika sayfası (`/Data/System/notifications.cfg`).
  - **Kullanıcılar:** **Kullanıcı Hesapları** yönetimi (`UserDetail` rol/parola/silme/geçiş) ve sistem geneli **`AdminAuthMode`** (`Parola` / `Yalnızca Onay`) ile çalışma zamanı izinlerinin yönetildiği **Yönetici Ayarları**.
  - **Sistem Hakkında:** Donanım Özellikleri alt sayfası (varsayılan olarak kenar çubuğu görünür), yapay zekâ destekli geliştirme bildirimi ve geliştirme ülkesi (**Türkiye**).
- **Dosya Yöneticisi (`filemanager.artapp`):** Çok sekmeli `TabBar`, **SVG tarzı çizgisel simgeli** `SidebarStyle::Docked` konum/sürücü kenar çubuğu ve USB Güvenli Çıkar, tıklanabilir **`Breadcrumb`** (`>` ayırıcılı, boş alana tıklayınca elle yol düzenleme), sıralanabilir **`TableView`** ve ızgara görünümü, **Marquee (sürükle-seç)** çoklu seçim, bulanık buzlu cam sağ tık ve sağ üst **`+` seçenekler dropdown menüleri**, **`F2`** anında yeniden adlandırma, `Ctrl+C`/`X`/`V` (`FILE_CUT`), uygulamalar arası ve klasör içine **Sürükle-Bırak (DnD)**, Katman 5 Özellikler ve POSIX İzinleri diyaloğunu (**Yolu Kopyala** dâhil) açan **Özellikler** öğesi ve **MIME çift tık başlatma**.
- **Sistem İzleyici (`monitor.artapp`):** Varsayılan olarak **Uygulamalar** sekmesinden açılan **tek pencereli** uygulama; **SVG tarzı çizgisel simgeli** `SidebarStyle::Docked` kenar çubuğu, **Uygulamalar** ve **İşlemler** tablolarında canlı görev başına **CPU (%)** ve **Bellek (%)** sütunları (SHM yüzeyleri dâhil), **Hizmetler** yönetimi (`Başlat` / `Durdur` / `Yeniden Başlat` + `[SVC]` koruma uyarısı), **Sistem** 2×2 gerçek zamanlı grafik paneli ve **Başlangıç** yöneticisi.
- **Terminal (`terminal.artapp`):** CSD başlık (etkin dizin rozeti + `Clear`/`Copy`), etkileşimli `ScrollState`, komut geçmişi, pano, DnD ve I-Beam imleci.
- **Donanım Yöneticisi (`devices.artapp`):** 4 CSD sekmesi (`İşlemci ve Güç`, `Ağ ve Ses`, `Ekran ve GPU`, `Depolama ve PCI`), `.artdrv` sürücü eşlemesi ve panoya **Raporu Kopyala**.

---

## Sistem Geneli Dosya Türü İlişkilendirmeleri (MIME)

Masaüstü (`DesktopAction::OpenVfsPath`), Spotlight araması, **Dosya Yöneticisi** ve kabuk `open <dosya>` komutu aynı uzantı eşleme kurallarını uygular:

- Metin / Yapılandırma / Kod (`.txt`, `.cfg`, `.md`, `.log`, `.rs`, `.toml`, `.json`, `.artloc` vb.) -> `/System/Apps/notepad.artapp`
- Görseller (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tga`, `.pnm` vb.) -> `/System/Apps/photos.artapp`
- Videolar (`.avi`, `.mjpeg`, `.mjpg`, `.y4m`, `.artvid`, `.mp4`, `.mov`, `.mkv`, `.webm`) -> `/System/Apps/video.artapp`
- Sesler (`.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.aiff`, `.au`, `.m4a`, `.aac`, `.artau`) -> `/System/Apps/media.artapp`
- Arşivler (`.zip`, `.tar`) -> `/System/Apps/archive.artapp`
- Paketler (`.artapp`) & Kısayollar (`.artcut`) -> Doğrudan çalıştırıcı / `installer.artapp`
