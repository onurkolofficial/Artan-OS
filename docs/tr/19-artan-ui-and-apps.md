# Faz 19 — Artan UI Gelişmiş Bileşenleri, Özel Pencere Yönetimi (CSD), Yerel `.artapp` Ekosistemi ve MIME

## Genel Bakış

Faz 19 ile Artan OS'un Ring 3 uygulama ekosistemi (**Artan SDK `libartan`** + **Artan UI `libartan-ui`**) modern **İstemci Tarafı Pencere Dekorasyonu (CSD)**, **boş alandan pencere taşıma**, **dinamik fare imleçleri**, **8 formatlı çekirdek görsel çözme sistem çağrısı**, Ring 0 ve Ring 3 genelinde tek kaynaklı **birleşik Artan UI kütüphanesi** (`artan-ui/`), **6 yeni günlük `.artapp` uygulaması**, **4 yeniden yazılmış çekirdek sistem uygulaması** ve **sistem genelinde MIME dosya türü eşlemesi** ile genişletildi. Eski komut satırı aracı `note.artapp` tamamen kaldırılarak yerini çok sekmeli grafik **Artan Not Defteri (`notepad.artapp`)** aldı.

---

## Faz 19A — Çekirdek Pencere Yönetimi, Sistem Çağrıları ve Artan UI (`libartan-ui`)

### Yeni Çekirdek Sistem Çağrıları ve Bayrakları (`shared/src/lib.rs`)
- **`win_flags::HIDE_TITLEBAR (1 << 5)`:** Sistem başlık çubuğunu gizleyerek uygulamaların Google Chrome tarzı kendi özel başlık/sekme çubuğunu çizmesini sağlarken, yuvarlatılmış buzlu cam pencere çerçevesini, 8 yönlü kenar/köşe yeniden boyutlandırmayı, Dockbar kapsülünü, canlı önizlemeyi ve `Alt+Tab` listesini korur.
- **`SYS_WIN_CTL (48)` (`win_ctl::*`):**
  - `BEGIN_DRAG (0)`: Uygulama içi özel başlık veya boş alandan (`DragRegionState`) gerçek `WindowManager` sürükleme (`DragOperation::Move`), kenar/köşe **Snap Preview** ve büyütülmüş pencereyi aşağı çekerek küçültme işlevlerini anında başlatır.
  - `MINIMIZE (1)`, `TOGGLE_MAXIMIZE (2)`, `CLOSE (3)`, `TOGGLE_ALWAYS_ON_TOP (5)`, `OPEN_WINDOW_MENU (6)`: CSD pencerelerin yerel pencere kontrolleri ve başlık sağ tık menüsü.
  - `SET_CURSOR (4)`: Uygulamaların çalışma zamanında dinamik imleç seçmesini sağlar (`cursor_kind::ARROW`, `IBEAM`, `HAND`, `RESIZE_*` — `kernel/src/ui/compositor.rs` içine `IBeam` ve `Hand` 16×18 imleç çizimleri eklendi).
- **`SYS_IMAGE_OP (49)` (`image_op::{PROBE, DECODE, DECODE_ANIM_FRAME}`):** Çekirdek `kernel/src/image/` 8 formatlı görsel motorunu (`PNG`, `JPEG`, animasyonlu `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`) tek yuvalı `AnimatedImage` önbelleğiyle doğrudan Ring 3 uygulamalara açar.
- **1080p SHM & İstemci Genişletmesi:** `MAX_SHM_BYTES` 12 MiB'a, `ipc.rs` ve `ArtanWindow` yüzey sınırları `1920×1080`'e yükseltildi; `Compositor::blit_argb_buffer_rounded` ile CSD pencereler yuvarlatılmış köşelerden taşmadan kırpılır.

### Tek Kaynaklı Birleşik Artan UI Çerçevesi (`artan-ui/`)
- Eski `kernel/src/ui/kit/` tamamen kaldırıldı; çekirdek kabuğu sistem işlevleri (`Alt+Tab`, Dock önizleme, Başlat Menüsü, Kilit Ekranı, Bildirimler, Diyaloglar, Bağlam Menüsü, Snap Layouts Flyout) ince **`kernel/src/ui/bridge.rs` (`KernelPainter`)** köprüsüyle, tüm Ring 3 `.artapp` uygulamaları ise **`sdk/libartan-ui` (`Canvas: UiPainter`)** ile aynı **`artan-ui`** kütüphanesini kullanır.
- **Ortak Çekirdek Modülleri (`artan-ui/src/`):** `color.rs` (`ThemeMode`, `Theme`, `Color`, `Rect`), `animation.rs` (`Easing`, `ScalarTween`, `RectTween`, `HoverTransition`), `icons.rs` (61 semantik `IconId` + saf tam sayılı vektör çizici), `state.rs` (`UiContext`, `UiState`, `MouseInput`).
- **Ortak Bileşen Kiti (`artan-ui/src/kit/`):** `button.rs`, `card.rs`, `label.rs`, `layout.rs`, `toggle.rs` (`44px`), `progressbar.rs`, `tabbar.rs` (`44px`), `scrollview.rs`, `listview.rs` (`44px` satır), `tableview.rs`, `textinput.rs`, `textbox.rs`, `textview.rs`, `contextmenu.rs`, `dialog.rs`, `modal.rs`, `toast.rs`, `snapflyout.rs`, `imageview.rs`.
- **`CsdState` & `DragRegionState` (`sdk/libartan-ui/src/chrome.rs`):** Tek satırda başlık çubuğu veya Google Chrome tarzı sekmeli (`+`, `x`, `— □ ×`, çift tık büyütme, boş alandan sürükleme, sağ tık pencere menüsü) CSD pencere yönetimi ve uygulama içi boş alan sürükleme.
- **`ScrollState`, `ListView`, `TableColumn`, `ContextMenuState`, `ModalDialog`, `TextInput` (çift/üçlü tık, sürükle-seç, şifre maskeleme, pano), `TextBox`** (satır numaraları, 32 seviyeli Geri Al/Yinele `Ctrl+Z`/`Ctrl+Y`, Bul/Değiştir `Ctrl+F`/`Ctrl+H`, I-Beam imleci) ve **`draw_image_view`**.

---

## Faz 19B — 6 Yeni Günlük `.artapp` Uygulaması

| Uygulama | Paket Yolu | Öne Çıkan Özellikler |
| --- | --- | --- |
| **Artan Not Defteri** | `/System/Apps/notepad.artapp` | Chrome tarzı çok sekmeli CSD başlık, satır numaraları, 32 seviyeli Geri Al/Yinele, Bul/Değiştir, Aç/Farklı Kaydet modalları, DnD, TR/EN `.artloc` |
| **Artan Fotoğraflar** | `/System/Apps/photos.artapp` | `SYS_IMAGE_OP` 8 format desteği (`PNG`/`JPEG`/animasyonlu `GIF`/`WebP`/`BMP`/`ICO`/`TGA`/`PNM`), yakınlaştırma/kaydırma, slayt gösterisi, tek tıkla **Duvar Kağıdı Yap** |
| **Artan Saat** | `/System/Apps/clock.artapp` | 4 CSD sekmesi: saf tam sayılı analog kadran + 6 Dünya Saati, milisaniyeli turlu Kronometre, Geri Sayım Sayacı ve kalıcı sesli Alarmlar (`audio_play_tone` + `notify`) |
| **Artan Video Oynatıcı** | `/System/Apps/video.artapp` | `SYS_VIDEO_OP` oynatıcı (`.avi`, `.mjpeg`, `.y4m`, `.artvid` oynatma + `.mp4`/`.mkv`/`.webm` üst veri), zaman çizelgesi arama çubuğu, kare-kare ilerleme, döngü |
| **Artan Medya Oynatıcı** | `/System/Apps/media.artapp` | `SYS_AUDIO_OP` + Intel HDA/AC'97 DMA oynatıcı (14 ses uzantısı), animasyonlu ekolayzer, ID3/Vorbis etiketleri, donanımsal ses seviyesi/sessiz ve `/Music` çalma listesi |
| **Artan Arşiv Yöneticisi** | `/System/Apps/archive.artapp` | Sıfır dış bağımlılıklı saf Rust `ustar` **TAR** ve **PKZIP** (`Stored` + tam RFC 1951 **DEFLATE** açıcı) gezgini, çıkarıcısı ve oluşturucusu |

---

## Faz 19C — Yeniden Yapılan 4 Sistem Uygulaması (Artan UI CSD)

- **Ayarlar (`settings.artapp`):** 4 CSD sekmesi (**Görünüm**, **Efektler FX**, yeni **Ekran ve Ses** — canlı `1024×768`..`1920×1080` çözünürlük değiştirme, Gece Işığı, parlaklık, HDA/AC'97 ses seviyesi/sessiz/ton testi — ve **Sistem**).
- **Terminal (`terminal.artapp`):** CSD başlık (etkin dizin rozeti + `Clear`/`Copy`), etkileşimli `ScrollState`, `keys::UP`/`DOWN` komut geçmişi, pano, DnD ve I-Beam imleci.
- **Dosya Yöneticisi (`filemanager.artapp`):** `720×490` CSD pencere, hızlı konumlar kenar çubuğu, kaydırılabilir `TableView`, sağ tık `ContextMenuState`, `Yeni Klasör`/`Sil` `ModalDialog`, sürükle-bırak ve doğrudan **MIME çift tık başlatma**.
- **Donanım Yöneticisi (`devices.artapp`):** 4 CSD sekmesi (`İşlemci ve Güç`, `Ağ ve Ses`, `Ekran ve GPU`, `Depolama ve PCI`), kaydırılabilir envanter ve panoya **Raporu Kopyala**.

---

## Faz 19D — Sistem Geneli Dosya Türü İlişkilendirmeleri (MIME)

Masaüstü (`DesktopAction::OpenVfsPath`), Spotlight araması, **Dosya Yöneticisi** ve kabuk `open <dosya>` komutu aynı uzantı eşleme kurallarını uygular:

- Metin / Yapılandırma / Kod (`.txt`, `.cfg`, `.md`, `.log`, `.rs`, `.toml`, `.json`, `.artloc` vb.) -> `/System/Apps/notepad.artapp`
- Görseller (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tga`, `.pnm` vb.) -> `/System/Apps/photos.artapp`
- Videolar (`.avi`, `.mjpeg`, `.mjpg`, `.y4m`, `.artvid`, `.mp4`, `.mov`, `.mkv`, `.webm`) -> `/System/Apps/video.artapp`
- Sesler (`.wav`, `.flac`, `.mp3`, `.ogg`, `.opus`, `.aiff`, `.au`, `.m4a`, `.aac`, `.artau`) -> `/System/Apps/media.artapp`
- Arşivler (`.zip`, `.tar`) -> `/System/Apps/archive.artapp`
- Paketler (`.artapp`) & Kısayollar (`.artcut`) -> Doğrudan çalıştırıcı / `installer.artapp`
