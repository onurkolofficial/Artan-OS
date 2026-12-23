# Faz 17: Masaüstü Üretkenlik Servisleri, Video Motoru ve Artan Capture

Bu belge **Faz 17A–17E** kapsamında Artan UI 1.5 masaüstüne eklenen üretkenlik servislerini, çok biçimli çekirdek video/görsel kodlayıcılarını, çerçevesiz yüzen **Artan Capture (`capture.artapp`)** uygulamasını ve canlı `/Artan/Users/<kullanici>/Desktop` `.artcut` eşitlemesini belgeler.

## 1. Faz 17A — Sistem Panosu (Clipboard) ve Uygulamalar Arası Sürükle-Bırak (DnD)
- **Çekirdek Panosu (`kernel/src/ui/ipc.rs`, `SYS_CLIPBOARD_SET`/`GET`):** Ring 0 `TextBox` ve tüm Ring 3 `.artapp` uygulamaları (`Terminal`, `Dosya Yöneticisi`, `Hesap Makinesi`, `libartan::clipboard`) arasında paylaşılan 64 KiB UTF-8/dosya yolu panosu (`Ctrl+C`, `Ctrl+V`, `Ctrl+X` ve `clip` kabuk komutu).
- **Uygulamalar Arası Sürükle-Bırak (`SYS_DND_BEGIN`, `SYS_DND_TAKE_DROP`):** Sürükleme sırasında imleç yanında buzlu cam hayalet rozeti görüntülenir; örneğin **Dosya Yöneticisi**'nden sürüklenen bir dosya yolu doğrudan **Artan Terminal**'e bırakılabilir.

## 2. Faz 17B — Bildirim Merkezi ve Anlık Toast Bildirimleri
- **`kernel/src/ui/notifications.rs`:** Panel sağındaki okunmamış/DND noktalı zil simgesine bağlı buzlu cam **Bildirim Merkezi** çekmecesi (bildirim geçmişi, kaynak/saat etiketi, tekil/toplu temizleme, Rahatsız Etme / *DND* kipi).
- **Canlı Toast Bildirimleri ve SDK API'si:** Ekran köşesinde TTL ilerleme çubuklu kayan toast kartları; Ring 3 uygulamalar için `SYS_NOTIFY (44)`, `libartan::notify(...)` ve `notify` kabuk komutu.

## 3. Faz 17C — Sanal Çalışma Alanları (`1–4`), Pencere Tutturma ve Snap Layouts Menüsü
- **Sanal Çalışma Alanları (`panel.rs`, `desktop.rs`, `window.rs`):** Panel üzerindeki `( (1) 2 3 4 )` kapsülü (tıklama, tekerlek, `Super/Alt+1..4`, `+Shift` ile pencere taşıma, açık pencere nokta göstergesi, `ws` komutu).
- **Pencere Tutturma (`SnapZone`) ve Snap Layouts (`kernel/src/ui/snap_flyout.rs`):** Kenar/köşe sürüklemede canlı buzlu cam önizleme, `Super`/`Ctrl+Alt+Ok` kısayolları, büyütme düğmesi üzerinde fare bekletildiğinde açılan 2×2 **Snap Layouts** menüsü (`50/50`, `66/34`, `50/25/25`, 4'lü ızgara), `PIN` rozetli **Her Zaman Üstte** ve başlık çubuğu sağ tık pencere menüsü (`snap` komutu).

## 4. Faz 17D — Spotlight, Doğal Video Motoru ve Artan Capture (`capture.artapp`)
- **Genel Arama (Spotlight):** Başlatıcı arama çubuğunda saf tam sayılı anlık hesap makinesi (`256*4` -> `= 1024`, Enter ile panoya kopyalama + toast), sistem hızlı eylemleri ve canlı kullanıcı dosya/video araması.
- **Sıfır Bağımlılıklı PNG & JPEG Kodlayıcılar (`kernel/src/image/{png_encode,jpeg_encode}.rs`):**
  - RGB24 PNG kodlayıcı (`screenshot` ve ekran görüntüsü alma).
  - Saf tam sayılı ITU-T T.81 Baseline 4:2:0 JPEG kodlayıcı (8×8 DCT, Huffman tabloları; canlı ekran kaydı kare kodlaması).
- **Çok Biçimli Çekirdek Video Motoru (`kernel/src/video/{mod,avi,y4m,containers}.rs`):**
  - Tam RIFF `.avi` (`MJPG` kodlayıcı + `idx1` dizini ve `MJPG`/`BI_RGB` çözücü), `.mjpeg`/`.mjpg`, `.y4m`, `.artvid` ve `.mp4`/`.mov`/`.mkv`/`.webm` üst veri çözümleme.
  - Sistem çağrıları: `SYS_CAPTURE_CTL (45)`, `SYS_VIDEO_OP (46)` ve `Canvas::blit_argb32`.
- **Çerçevesiz Yüzen Artan Capture (`apps/artan_capture`, `/System/Apps/capture.artapp`):**
  - `win_flags::{BORDERLESS, ALWAYS_ON_TOP, TOP_CENTER, NO_RESIZE, SKIP_TASKBAR}` bayraklarıyla ekranın üst ortasında `560×54` yüzen araç çubuğu olarak açılır (`PrintScreen` / `Shift+PrintScreen`, `capture` komutu).
  - `[Kamera | Video]` kip seçimi, `Tam Ekran / Alan Seçimi`, PNG ekran görüntüsü (`/Artan/Users/<kullanici>/Pictures/screenshot_*.png`), RIFF `.avi` ekran video kaydı (`/Artan/Users/<kullanici>/Videos/recording_*.avi`), kayıt sırasında canlı `● REC MM:SS | kare | Durdur` kapsülü ve kayıt bitiminde toast bildirimi.
  - Bağımsız video oynatıcı uygulaması **`video.artapp`** Faz 19B / 19D kapsamında ayrı olarak planlanmıştır.

## 5. Faz 17E — `.artcut` Kısayol Biçimi ve Canlı Masaüstü Klasörü Eşitlemesi
- **`shared/src/artcut.rs` & `kernel/src/ui/surface.rs`:** Sıfır ayırmalı `.artcut` kısayol biçimi; `/Artan/Users/<kullanici>/Desktop/` içindeki tüm gerçek dosyalar, klasörler ve `.artcut` kısayolları masaüstünde doğrudan gösterilir.
- **Çift Yönlü Anlık Eşitleme (`fs::desktop_dir_generation()`):** Dosya Yöneticisi veya Terminal üzerinden masaüstü klasöründe yapılan değişiklikler `O(1)` nesil sayacıyla masaüstüne anında yansır; masaüstü sağ tık `Yeni Klasör` / `Ekran Görüntüsü` ve Dosya Yöneticisi içinde `[CUT]` / `[VID]` etiketli öğelerin doğrudan açılması desteklenir.
