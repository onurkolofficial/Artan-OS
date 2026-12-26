# Masaüstü Üretkenlik Servisleri, Video/Kamera Motoru ve Artan Capture

Bu belge Artan UI masaüstündeki üretkenlik servislerini, çok biçimli çekirdek video/görsel/ses kodlayıcılarını, 3 kipli çerçevesiz yüzen **Artan Capture (`capture.artapp`)** uygulamasını, bağımsız **`video.artapp`** ve **`camera.artapp`** uygulamalarını ve canlı `/Artan/Users/<kullanici>/Desktop` `.artcut` eşitlemesini belgeler.

## 1. Sistem Panosu (Clipboard) ve Uygulamalar Arası Sürükle-Bırak (DnD)
- **Çekirdek Panosu (`kernel/src/ui/ipc.rs`, `SYS_CLIPBOARD_SET`/`GET`):** Ring 0 ve tüm Ring 3 `.artapp` uygulamaları (`Terminal`, `Dosya Yöneticisi`, `Masaüstü`, `Not Defteri`, `libartan::clipboard`) arasında paylaşılan 64 KiB UTF-8 / dosya yolu / **`FILE_CUT`** kes-yapıştır panosu (`Ctrl+C`, `Ctrl+X`, `Ctrl+V` ve `clip` kabuk komutu).
- **Uygulamalar Arası ve Klasör İçi Sürükle-Bırak (`SYS_DND_BEGIN`, `SYS_DND_TAKE_DROP`, `HIT_TEST_WINDOW`):** Sürükleme sırasında imleç yanında buzlu cam hayalet rozeti görüntülenir. **Dosya Yöneticisi <-> Masaüstü** arasında çift yönlü dosya taşıma/bırakma, dosyaları doğrudan klasörlerin içine bırakma, **Başlatıcı -> Masaüstü** `.artcut` kısayol sürükleme ve dosya yollarını doğrudan **Terminal** veya **Not Defteri** pencerelerine bırakma desteklenir.

## 2. Bildirim Merkezi, Anlık Toast ve Layer 5 OSD
- **`kernel/src/ui/notifications.rs`:** Panel sağındaki okunmamış/DND noktalı zil simgesine bağlı buzlu cam **Bildirim Merkezi** çekmecesi (bildirim geçmişi, kaynak/saat etiketi, tekil/toplu temizleme, Rahatsız Etme / *DND* kipi).
- **Canlı Toast Bildirimleri ve SDK API'si:** Ekran köşesinde TTL ilerleme çubuklu kayan toast kartları (`SYS_NOTIFY (44)`, `libartan::notify(...)`, `notify` komutu).
- **Donanım Kısayolları OSD (`artan-ui/src/kit/osd.rs`):** `Fn+` / medya ses ve parlaklık tuşlarına basıldığında ekran üzerinde anlık buzlu cam **Ses / Sessiz / Parlaklık** OSD göstergesi belirir.

## 3. Sanal Çalışma Alanları (`1–4`), Pencere Tutturma ve Snap Layouts Menüsü
- **Sanal Çalışma Alanları (`shell.artapp`, `desktop.rs`, `window.rs`):** Panel üzerindeki `( (1) 2 3 4 )` kapsülü (tıklama, tekerlek, `Super/Alt+1..4`, `+Shift` ile pencere taşıma, açık pencere nokta göstergesi, `ws` komutu).
- **Pencere Tutturma (`SnapZone`) ve Snap Layouts (`artan-ui/src/kit/snapflyout.rs`):** Kenar/köşe sürüklemede canlı buzlu cam önizleme, `Super`/`Ctrl+Alt+Ok` kısayolları, hem standart hem **CSD (`HIDE_TITLEBAR`)** pencerelerin büyütme düğmesi üzerinde fare bekletildiğinde açılan 2×2 **Snap Layouts** menüsü (`50/50`, `66/34`, `50/25/25`, 4'lü ızgara), `PIN` rozetli **Her Zaman Üstte** ve başlık çubuğu sağ tık pencere menüsü (`snap` komutu).

## 4. Spotlight, Video/Kamera Motoru ve 3 Kipli Artan Capture (`capture.artapp`)
- **Genel Arama (Spotlight):** Başlatıcı arama çubuğunda saf tam sayılı anlık hesap makinesi (`256*4` -> `= 1024`, Enter ile panoya kopyalama + toast), sistem hızlı eylemleri ve canlı kullanıcı dosya/medya araması.
- **Sıfır Bağımlılıklı PNG & JPEG Kodlayıcılar (`kernel/src/image/{png_encode,jpeg_encode}.rs`):**
  - RGB24 PNG kodlayıcı (`screenshot`, ekran görüntüsü ve kamera fotoğraf çekimi).
  - Saf tam sayılı ITU-T T.81 Baseline 4:2:0 JPEG kodlayıcı (8×8 DCT, Huffman tabloları; canlı ekran ve kamera video kaydı).
- **Çok Biçimli Çekirdek Video Motoru (`kernel/src/video/{mod,avi,y4m,containers}.rs`):**
  - Tam RIFF `.avi` (`MJPG` kodlayıcı + `idx1` dizini ve `MJPG`/`BI_RGB` çözücü), `.mjpeg`/`.mjpg`, `.y4m`, `.artvid` ve `.mp4`/`.mov`/`.mkv`/`.webm` üst veri çözümleme.
  - Sistem çağrıları: `SYS_CAPTURE_CTL (45)`, `SYS_VIDEO_OP (46)`, `SYS_AUDIO_OP (47)` (mikrofon `.wav` kaydı), `SYS_CAMERA_OP (56)` ve `Canvas::blit_argb32`.
- **Çerçevesiz Yüzen Artan Capture (`apps/artan_capture`, `/System/Apps/capture.artapp`):**
  - `win_flags::{BORDERLESS, ALWAYS_ON_TOP, TOP_CENTER, NO_RESIZE, SKIP_TASKBAR}` bayraklarıyla ekranın üst ortasında **`620×54`** yüzen araç çubuğu olarak açılır (`PrintScreen` / `Shift+PrintScreen`, `capture` komutu).
  - **3 Yakalama Kipi:** `[Fotoğraf PNG | Ekran Videosu AVI | Sesli Mikrofon WAV]`.
  - **Fotoğraf & Ekran Videosu:** Tam ekran veya bölge seçimi, PNG ekran görüntüsü (`/Artan/Users/<kullanici>/Pictures/screenshot_*.png`), RIFF `.avi` ekran video kaydı (`/Artan/Users/<kullanici>/Videos/recording_*.avi`) ve video kaydı sırasında etkinleştirilebilen **Mikrofon (`Video Mic`)** anahtarı.
  - **Sesli Mikrofon Kaydı:** Intel HDA Input Stream 0 DMA (`audio_hda.artdrv`) üzerinden 16 kHz mono PCM kayıt ve `/Artan/Users/<kullanici>/Music/voice_*.wav` olarak kaydetme; kayıt sırasında canlı `● REC MM:SS | Durdur` kapsülü ve tamamlandığında toast bildirimi.
- **Bağımsız Video Oynatıcı (`video.artapp`) ve Kamera Uygulaması (`camera.artapp`):**
  - `/System/Apps/video.artapp`: `.avi`, `.mjpeg`, `.y4m`, `.artvid` oynatma, zaman çizelgesi arama ve kare-kare ilerleme.
  - `/System/Apps/camera.artapp`: `camera_uvc.artdrv` sürücüsüyle canlı önizleme, PNG fotoğraf çekimi, AVI video kaydı ve üst panel durum kapsülünde canlı kamera gizlilik noktası.

## 5. `.artcut` Kısayol Biçimi, `F2` Yeniden Adlandırma ve Canlı Masaüstü Eşitlemesi
- **`shared/src/artcut.rs` & `apps/artan_desktop`:** Sıfır ayırmalı `.artcut` kısayol biçimi; `/Artan/Users/<kullanici>/Desktop/` içindeki tüm gerçek dosyalar, klasörler ve `.artcut` kısayolları masaüstünde doğrudan gösterilir.
- **Çift Yönlü Anlık Eşitleme & `F2` Yerinde Yeniden Adlandırma:** `fs::desktop_dir_generation()` O(1) sayacıyla Dosya Yöneticisi veya Terminal değişiklikleri anında yansır. Hem Masaüstü hem Dosya Yöneticisi'nde **`F2`** tuşuyla (açılır pencere açmadan doğrudan dosya etiketi üzerinde) anında yeniden adlandırma (`SYS_FS_OP::RENAME`) desteklenir.
