# Artan UI Masaüstü Mimarisi: Paneller, Pencereler ve Uygulama Yaşam Döngüsü

Faz 7C (**Başlat Menüsü & Duvar Kağıdı Yöneticisi**) ve Faz 7E (**Artan UI Bileşen Kütüphanesi**) öncesinde `kernel/src/ui/` alt sistemi modüler bileşenlere ayrılmış; panel düzeni, dinamik pencere yönetimi ve resmi uygulama yaşam döngüsü (`DesktopApp`) mimarisi kurulmuştur.

## 1. Modüler `kernel/src/ui/` Dosya Yapısı

| Dosya | Sorumluluk |
| :--- | :--- |
| `kernel/src/ui/mod.rs` | Kesme güdümlü (`sti; hlt`) ana olay döngüsü, hızlı `O(1)` imleç yenileme (`scene_cache`) ve tarama satırı fark aktarımı (`present_diff`). |
| `kernel/src/ui/theme.rs` | `Rect` geometri yardımcıları ve `/System/ui/Themes/artan-ui.cfg` renk paleti yükleyicisi (`ArtanTheme`). |
| `kernel/src/ui/lifecycle.rs` | `DesktopApp` yaşam döngüsü arayüzü (`onCreate`, `onStart`, `onResume`, `onPause`, `onSaveState`, `onClose`), `AppState` ve `AppContext`. |
| `kernel/src/ui/panel.rs` | 3 seçenekli panel düzeni (`PanelMode`), kullanılabilir çalışma alanı (`WorkArea`) hesabı, görev çubuğu ve RTC saat rozeti. |
| `kernel/src/ui/dock_preview.rs` | Panel/dockbar pencere düğmesi üzerinde fareyle beklendiğinde (`250 ms`) açılan canlı küçük resimli buzlu cam önizleme kartı (`Layer 4`). |
| `kernel/src/ui/task_switcher.rs` | `Alt+Tab` / `Alt+Shift+Tab` ile açılan, son kullanım sırasına (`MRU`) göre canlı pencere küçük resimlerini gösteren ortalanmış buzlu cam pencere değiştirici (`Layer 5`). |
| `kernel/src/ui/surface.rs` | Etkileşimli masaüstü çalışma yüzeyi (`DesktopSurface`), `FocusTarget` odak modeli, fare yakalama (*pointer capture*) ve ileriki kısayol/marquee ızgara temeli. |
| `kernel/src/ui/window.rs` | Dinamik `Vec<Window>` pencere yöneticisi, açık odak takibi (`active_focus`), `z_order` yığını, 3 başlık kontrolü (`—`, `□`, `×`) ve 8 yönlü kenar-köşe boyutlandırma. |
| `kernel/src/ui/apps/terminal.rs` | Bloklamayan (*non-blocking*) Ring 3 süreç izlemeli `Artan Terminal` uygulaması. |
| `kernel/src/ui/apps/filemanager.rs` | Son konumu `/Data/Artan/filemanager.state` dosyasında saklayan esnek satırlı `Dosya Yöneticisi`. |
| `kernel/src/ui/apps/monitor.rs` | Yeniden boyutlandırmaya duyarlı canlı `Sistem İzleyici` uygulaması. |
| `kernel/src/ui/desktop.rs` | Tema, `PanelManager` ve `WindowManager` arasındaki üst düzey koordinatör (`ArtanDesktop`). |

---

## 2. Üç Seçenekli Panel Düzeni (`PanelManager`)

Kullanıcı masaüstü panel yerleşimini çalışma zamanında hem sistem çekmecesindeki `[P:Ust]` / `[P:Alt]` / `[P:Ust+Alt]` rozetine tıklayarak hem de `panel` kabuk komutuyla anında değiştirebilir. Seçilen düzen `/Data/System/desktop.cfg` dosyasına kalıcı olarak kaydedilir ve sonraki açılışlarda otomatik yüklenir.

1. **Sadece Üst (`PanelMode::TopOnly` — `panel top` / `panel ust`):**
   - Ekranın üstünde `34 px` yüksekliğinde tek buzlu cam bar yer alır (`WorkArea = [0, 34, W, H - 34]`).
   - Sol: `ARTAN OS` marka butonu + hızlı başlatıcılar (`+T`, `+D`, `+S`).
   - Orta: Açık/simge durumundaki pencerelerin dinamik görev çubuğu düğmeleri.
   - Sağ: `Blur/RAM` telemetrisi, panel düzeni seçicisi ve canlı CMOS/RTC tarih-saat rozeti.
2. **Sadece Alt (`PanelMode::BottomOnly` — `panel bottom` / `panel alt`):**
   - Ekranın altında `38 px` yüksekliğinde görev çubuğu yer alır (`WorkArea = [0, 0, W, H - 38]`); pencereler ekranın en üst kenarına kadar taşınabilir ve büyütülebilir.
3. **Üst ve Alt (`PanelMode::TopAndBottom` — `panel both` / `panel ikisi`):**
   - **Üst Durum Çubuğu (`30 px`):** `ARTAN OS` butonu, aktif odaklanmış pencerenin başlığı + yaşam döngüsü durumu (ör. `Artan Terminal [onResume]`), telemetri ve RTC saat.
   - **Alt Görev Çubuğu (`38 px`):** Tam etiketli uygulama başlatıcılar (`+Terminal`, `+Dosyalar`, `+Sistem`) ve açık pencere listesi (`WorkArea = [0, 30, W, H - 68]`).

Panel düzeni veya **Yüzen Panel** (`panel_floating=true|false` — yanlardan `12 px`, üst/alttan `8 px` boşluk, `10 px` yuvarlatılmış cam köşe ve yumuşak gölge; **Görünüm ve Duvar Kağıdı** penceresinden veya `panel float [on|off]` komutuyla canlı açılıp kapatılabilir) değiştirildiğinde `WindowManager::on_work_area_changed` çağrılarak tam ekran (`Maximized`) ve yüzen (`Normal`) pencereler yeni `WorkArea` sınırlarına otomatik hizalanır.

---

## 3. Dinamik Pencere Yapısı ve 8 Yönlü Boyutlandırma (`WindowManager`)

Sabit dizi yapısı kaldırılarak benzersiz `WindowId` kimlikli dinamik `Vec<Window>` ve `z_order: Vec<WindowId>` mimarisine geçilmiştir:

- **3 Başlık Çubuğu Kontrol Düğmesi:**
  - **`—` (Simge Durumuna Küçült / Minimize):** Pencereyi gizleyip görev çubuğunda bekletir (`WindowState::Minimized`), uygulamaya `onPause` gönderir ve sıradaki görünür pencereye odak verir (`onResume`).
  - **`□` (Tam Ekran / Geri Yükle — Maximize / Restore):** Pencereyi aktif `WorkArea` sınırlarına genişletir veya önceki yüzen konumuna (`saved_rect`) döndürür (`onResize`). Başlık çubuğuna çift tıklama ve tam ekrandayken aşağı sürükleme (*pull-down unmaximize*) de desteklenir.
  - **`×` (Kapat / Close):** `onSaveState -> onPause -> onClose` sırasını çalıştırır, pencereyi listeden silip belleğini serbest bırakır.
- **8 Yönlü Kenar ve Köşe Yeniden Boyutlandırma (`ResizeEdge`):**
  - Normal durumdaki her pencere `N`, `S`, `E`, `W` kenarlarından ve `NW`, `NE`, `SW`, `SE` köşelerinden fareyle tutulup gerçek zamanlı boyutlandırılabilir.
  - Fare kenar veya köşe üzerine geldiğinde imleç şekli otomatik olarak `<->`, `^/v` veya çapraz boyutlandırma oklarına (`CursorShape`) dönüşür; her uygulama kendi minimum `(min_w, min_h)` sınırını korur.

---

## 4. Uygulama Yaşam Döngüsü (`DesktopApp`)

Tüm masaüstü uygulamaları `kernel/src/ui/lifecycle.rs` içindeki `DesktopApp` trait'ini uygular:

```text
spawn_window() ──► onCreate ──► onResize ──► onStart ──► onResume (Odaklanmış / Aktif)
                                                ▲            │
                                   (Geri Yükle) │            ▼ (Odak Kaybı / Minimize)
                                                └─────── onPause
                                                             │
                                                   [×] Kapat ▼
                                                       onSaveState (/Data/Artan/*)
                                                             │
                                                             ▼
                                                          onClose ──► Bellek İadesi
```

- **`onCreate(&mut self, ctx)`:** Uygulama örneği oluşturulduğunda bir kez çağrılır (`Dosya Yöneticisi` son dizini `/Data/Artan/filemanager.state` dosyasından geri yükler).
- **`onStart(&mut self, ctx)`:** Pencere görünür masaüstü alanına girdiğinde (ilk açılış veya simge durumundan geri dönüş) çağrılır.
- **`onResume(&mut self, ctx)`:** Pencere ön plana gelip klavye/fare odağını aldığında çağrılır.
- **`onPause(&mut self, ctx)`:** Başka bir pencere odaklandığında veya pencere simge durumuna küçültüldüğünde çağrılır.
- **`onSaveState(&mut self, ctx)`:** Kapatılmadan hemen önce veya `sync` komutu sırasında kalıcı durum verilerini `/Data/Artan/*` altına yazar.
- **`onClose(&mut self, ctx) -> bool`:** Son kaynak temizliğini yapar; `true` döndüğünde pencere yok edilir.
- **Olay Kancaları:** `onResize`, `onKey`, `onMouse`, `onTick` ve `onRender`.

## 5. Masaüstü Yüzeyi (`DesktopSurface`) ve Odaklanma Modeli (`FocusTarget`)

Sahne birleştirme ve girdi yönlendirmesi 4 katmanlı yığın yapısıyla çalışır:
`Katman 0: Duvar Kağıdı` ──► `Katman 1: Masaüstü Yüzeyi (DesktopSurface)` ──► `Katman 2: Pencereler (WindowManager)` ──► `Katman 3: Paneller (PanelManager)`.

- **Açık Odak Hedefi (`FocusTarget::Desktop` vs `FocusTarget::Window(WindowId)`):**
  - En üstteki görünür pencere ile odaklanmış pencere kavramları birbirinden ayrılmıştır (`WindowManager::active_focus`).
  - Kullanıcı pencerelerin ve panellerin dışındaki boş masaüstü alanına tıkladığında odak `FocusTarget::Desktop` olur (`DesktopSurface::onFocus`).
  - Daha önce odaklanmış pencereye otomatik olarak **`onPause`** gönderilir (`unfocus_all`); tüm pencerelerin başlık çubukları, kenarlıkları ve görev çubuğu düğmeleri pasif görünüme geçer ve üst durum çubuğunda `Masaustu [Odakli]` gösterilir.
  - Masaüstü odaklıyken basılan klavye tuşları arka plandaki pencerelere sızmaz (`Tab` tuşu veya pencereye/görev çubuğuna tıklama odağı tekrar pencereye `onResume` ile taşır).
  - Arka plandaki odaksız bir pencerenin `—` (Simge Durumu) veya `×` (Kapat) düğmesine basıldığında mevcut odak çalınmadan işlem tamamlanır; son görünür pencere kapatıldığında veya küçültüldüğünde odak otomatik olarak masaüstüne döner.
- **İleriki Fazlar İçin Hazır Altyapı (`surface.rs`):**
  - Boş masaüstünde başlatılan sol tık sürüklemeleri tuş bırakılana kadar `DesktopSurface` tarafından yakalanır (*pointer capture*), böylece Faz 7C sonrasında eklenecek **marquee seçim dikdörtgeni** pencerelerin üzerinden geçerken pencereleri yanlışlıkla tutmaz.
  - Aktif `WorkArea` sınırlarına duyarlı `86x90` piksellik kısayol hücre ızgarası (`grid_dimensions`, `cell_rect`, `cell_at`) masaüstü kısayolları için hazır tanımlanmıştır.

## 6. Yeni Kabuk Komutları

- `panel [top | bottom | both]` (`ust | alt | ikisi`): Aktif panel düzenini gösterir veya canlı olarak değiştirip diske kaydeder.
- `open <terminal | filemanager | monitor | settings>`: İlgili yerleşik uygulamanın yeni bir pencere örneğini dinamik olarak açar.
- `wm` (veya `windows`): Açık pencerelerin `WindowId`, konum/boyut, `WindowState`, `AppState` ve aktif odak hedefini (`focus=Desktop` / `focus=Window#N`) listeler.
