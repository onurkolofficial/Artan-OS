# Artan OS Standart MVC Uygulama Mimarisi (`artan-ui` ve `sdk/libartan-ui`)

Artan OS, tüm Ring 3 grafik uygulamalarını ve hibrit kabuk katmanlarını `artan-ui` (`id.rs`, `view_tree.rs`) ile `sdk/libartan-ui` (`mvc.rs`) üzerine kurulu, sıfır dış bağımlılıklı ve saf tamsayılı standart bir **MVC (Model–View–Controller + Layout + Data)** mimarisinde birleştirir.

`apps/` altındaki tüm yerleşik uygulamalar bu yapıyı kullanır ve `scripts/new-app.py` yeni projeleri aynı standartta oluşturur; bu temel aynı zamanda **Faz 26B — Artan Software Studio (`studio.artapp`)** yerel geliştirme ortamının proje yapısını belirler.

---

## 1. Standart Proje Klasör Yapısı

Statik kaynaklar proje kökünde (`assets/`, `locales/`, `app.manifest`), tüm Rust uygulama kodları ise `src/` altında katmanlara ayrılmış MVC modüllerinde yer alır:

```text
apps/artan_<ad>/
├── .cargo/config.toml           # ../../sdk/libartan/linker.ld ile statik ELF64 bağlama
├── Cargo.toml                   # Saf #![no_std] + alloc (yalnızca libartan & libartan-ui)
├── app.manifest                 # .artapp paket üst verisi, simge ve izinler
├── assets/
│   └── icon.png                 # .artapp içine gömülen 48×48 RGBA PNG simge
├── locales/
│   ├── en-US.artloc             # İngilizce dizeler (tr-TR ile %100 anahtar eşitliği)
│   └── tr-TR.artloc             # Türkçe dizeler
└── src/
    ├── main.rs                  # En sade kök: modül bildirimleri + libartan::entry_point!(app::run)
    ├── app.rs                   # Pencere durumu, AppHandler yaşam döngüsü ve run() girişi
    ├── id.rs                    # artan_ids! { ... } ile derleme zamanı bileşen kimlikleri
    ├── data/                    # Kalıcı depolar, VFS G/Ç, IPC ve sürücü/servis bağdaştırıcıları
    ├── models/                  # Saf alan durumu, veri yapıları, AppRoute yönlendirme enum'ları
    ├── layouts/                 # Tamsayı geometri hesabı ve ViewTree eleman kaydı
    ├── controllers/             # Girdi işleme, komutlar, klavye kısayolları ve durum değişimi
    └── views/                   # ViewTree dikdörtgenlerinden saf Canvas çizimi
```

> **Sorumluluk Ayrımı Kuralı:** `views/` yalnızca `ViewTree` dikdörtgenlerini ve `models/` verilerini çizer; `layouts/` geometriyi hesaplayıp elemanları `ViewTree` içine kaydeder; `controllers/` durumu değiştirip `data/` katmanını çağırır; `main.rs` içinde iş mantığı bulunmaz.

---

## 2. Birleşik Bileşen Kimlik Erişimi (`getById`)

Artan UI (`artan-ui/src/id.rs`), hem derleme zamanı `WidgetId` sabitleri hem de çalışma zamanı `&str` / `&String` adları için `IntoUiId` trait'i üzerinden deterministik, sıfır tahsisli 32-bit FNV-1a kimlikleri sunar.

Derleme zamanı kimliklerini `src/id.rs` içinde `artan_ids!` makrosuyla tanımlayın:

```rust
use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    CONTENT_CARD = "main.content_card",
    BTN_PRIMARY  = "main.btn_primary",
    BTN_RESET    = "main.btn_reset",
}

// Dinamik indeksli bileşenler (liste satırları, sekmeler, masaüstü hücreleri vb.):
pub fn row_id(index: usize) -> WidgetId {
    ui_id_indexed("list.row", index)
}
```

`ui_id("main.btn_primary")` derleme zamanında ve çalışma zamanında birebir aynı `u32` değerini ürettiği için **her iki söz dizimi tüm `ViewTree` metotlarında birlikte kullanılabilir**:

```rust
// Derleme zamanı sabit erişimi (otomatik tamamlama + yazım denetimi)
let node_a = tree.getById(id::BTN_PRIMARY);
let rect_a = tree.rectOf(id::BTN_PRIMARY);

// Metin tabanlı dinamik erişim (betikler ve görsel arayüz editörü için ideal)
let node_b = tree.getById("main.btn_primary");
let rect_b = tree.rectOf("main.btn_primary");

assert_eq!(node_a.map(|n| n.id), node_b.map(|n| n.id));
```

---

## 3. `ViewTree` ve `ElementNode` API Referansı

`ViewTree` (`artan-ui/src/view_tree.rs`), her düzen geçişinde kayıtlı tüm bileşenlerin konumunu, görünürlüğünü, etkinliğini, klavye odak sırasını, z-sırasını ve ipucu (tooltip) anahtarını tutarak `layouts/`, `controllers/` ve `views/` katmanlarını birbirine bağlar.

### Eleman Kaydı (`layouts/`)
```rust
tree.beginLayout(); // Odak, gizli ve devre dışı durumlarını koruyarak yeni düzen geçişi başlatır
shell.register(&mut tree);

tree.register(id::BTN_PRIMARY, Rect::new(14, 52, 136, 30))
    .focusable()
    .with_z(1)
    .with_tooltip("myapp.tooltip.primary")
    .with_tag(10);
```

### Sorgulama, Durum Değiştirme ve Etkileşim (`controllers/` ve `views/`)

| Metot | Açıklama |
| :--- | :--- |
| `beginLayout()` | Odak, `hidden_ids` ve `disabled_ids` durumlarını koruyarak yeni düzen geçişini başlatır. |
| `register(id, rect) -> &mut ElementNode` | Bileşen geometrisini kaydeder; zincirleme `.focusable()`, `.with_z(i16)`, `.with_tooltip(&'static str)`, `.with_tag(u32)`, `.set_visible(bool)`, `.set_enabled(bool)` eklenebilir. |
| `getById(id) -> Option<&ElementNode>` | `id::VIEW_ID` veya `"view_id"` ile kayıtlı düğümü sorgular. |
| `getByIdMut(id) -> Option<&mut ElementNode>` | `id::VIEW_ID` veya `"view_id"` ile değiştirilebilir düğüm erişimi sağlar. |
| `rectOf(id) -> Rect` | Eleman kayıtlı ve görünürse `Rect`, değilse boş `Rect` döndürür. |
| `rawRectOf(id) -> Rect` | Görünürlükten bağımsız olarak kayıtlı `Rect` değerini döndürür. |
| `setVisible(id, bool)` / `isVisible(id)` | Düzen geçişleri boyunca kalıcı görünürlük kontrolü (gizlenirse odağı temizler). |
| `setEnabled(id, bool)` / `isEnabled(id)` | Düzen geçişleri boyunca kalıcı etkinlik kontrolü (devre dışı bırakılırsa odağı temizler). |
| `focusById(id)` / `clearFocus()` / `focusedId()` / `isFocused(id)` | Açık klavye odağı yönetimi. |
| `focusNext()` / `focusPrev()` | Görünür, etkin ve `.focusable()` bileşenler arasında otomatik döngüsel `Tab` / `Shift+Tab` odak geçişi. |
| `hitTest(x, y) -> Option<WidgetId>` | `(x, y)` noktasındaki en üst etkileşimli bileşeni (`z_order` ve kayıt sırasına göre) döndürür. |
| `tooltipAt(x, y) -> Option<(WidgetId, Rect, &'static str)>` | `Tooltip::set_hover` için `(x, y)` konumundaki ipucu hedefini ve `.artloc` anahtarını döndürür. |
| `interact(&mut ui, id, ev) -> bool` | Eleman kayıtlı, görünür ve etkinse `UiState::interact` çağrısını yürütür. |

---

## 4. Ekran ve Alt Sayfa Yönlendiricisi (`AppRouter<R>`)

Çok ekranlı uygulamalar (`Ayarlar`, `Sistem İzleyici`, `Donanım`, `Saat`, `UIKit` veya `tabs`/`sidebar` şablonları) ileri/geri geçmişi için `AppRouter<R: Copy + PartialEq>` kullanır:

```rust
use libartan_ui::AppRouter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRoute { Home, Details, Settings }

let mut router = AppRouter::new(AppRoute::Home);
router.push(AppRoute::Details);      // İleri geçmişi keser ve yeni rotaya geçer
assert!(router.can_back());
router.back();                       // AppRoute::Home rotasına döner
router.forward();                    // AppRoute::Details rotasına ilerler
router.replace(AppRoute::Settings);  // Geçmişi büyütmeden geçerli rotayı değiştirir
router.reset(AppRoute::Home);        // Geçmişi tek kök rotaya sıfırlar
```

---

## 5. Hazır Ring 3 Düzen Şablonları (`sdk/libartan-ui/src/mvc.rs`)

CSD başlık çubuğu, araç çubuğu, kenar çubuğu, bölünmüş panel ve durum çubuğu hesaplarını her uygulamada tekrar yazmak yerine SDK'nın 4 saf tamsayılı düzen iskeletini kullanın. Her şablon `libartan_ui::slot_id` yuvalarını (`HEADER`, `TOOLBAR`, `AUX_BAR`, `SIDEBAR`, `BODY`, `LEFT_PANE`, `RIGHT_PANE`, `STATUSBAR`) otomatik olarak `ViewTree`'ye kaydeder:

| Şablon | Yapı | Kullanım Alanı |
| :--- | :--- | :--- |
| **`CsdToolbarLayout`** | CSD Başlık + isteğe bağlı Araç Çubuğu + Gövde + isteğe bağlı Durum Çubuğu | Araçlar, görüntüleyiciler, editörler (`Hesap Makinesi`, `Arşiv`, `Fotoğraflar`) |
| **`TabWorkspaceLayout`** | Chrome tarzı CSD Sekme Çubuğu + Araç Çubuğu + açılır Yardımcı Çubuk + Gövde + Durum Çubuğu | Sekmeli editörler ve çok belgeli uygulamalar (`Not Defteri`, `Saat`) |
| **`SidebarDetailLayout`** | CSD Başlık + dar ekranda gizlenebilen Sol Kenar Çubuğu + İçerik + Durum Çubuğu | Ayarlar, gezginler, izleyiciler (`Ayarlar`, `Dosya Yöneticisi`, `Sistem İzleyici`) |
| **`SplitWorkspaceLayout`** | CSD Başlık + isteğe bağlı Araç Çubuğu + sürüklenebilir `SplitPane` (`LEFT_PANE` / `RIGHT_PANE`) + Durum Çubuğu | İki bölmeli çalışma alanları ve karşılaştırma görünümleri |

```rust
use libartan_ui::{slot_id, CsdToolbarLayout, ViewTree};

let shell = CsdToolbarLayout::compute(width, height, 48, 28, 14);
tree.beginLayout();
shell.register(&mut tree);
let body_rect = tree.rectOf(slot_id::BODY);
```

---

## 6. Yeni Uygulama Üretme ve Paketleme (`scripts/new-app.py`)

Sıfır uyarılı, anında derlenebilir bir Artan MVC uygulaması oluşturmak için `scripts/new-app.py` (veya `.bat` / `.ps1` / `.sh` başlatıcılarını) kullanın:

```bash
# Standart CSD + Araç Çubuğu MVC uygulaması (varsayılan) -> apps/artan_notlar
python scripts/new-app.py notlar --title "Hızlı Notlar" --id "com.example.notlar"

# AppRouter destekli sekmeli çalışma alanı
python scripts/new-app.py okuyucu --layout tabs --title "Belge Okuyucu"

# Duyarlı kenar çubuğu + detay görünümü
python scripts/new-app.py pano --layout sidebar --category System

# Sürüklenebilir çift bölmeli SplitPane çalışma alanı
python scripts/new-app.py karsilastir --layout split

# Ring 3 konsol / terminal CLI aracı (yalnızca libartan)
python scripts/new-app.py hextool --layout cli

# CRC32 doğrulamalı .artapp paketini (ve isteğe bağlı kurucuyu) derle ve paketle
python scripts/build-app.py apps/artan_notlar --release --installer
```

Üretilen her grafik uygulama projesinde otomatik olarak şunlar bulunur:
- Göreli `Cargo.toml` ve `.cargo/config.toml` yolları (`apps/` içinde veya herhangi bir `--out-dir` altında sorunsuz derlenir),
- Otomatik oluşturulan 48×48 RGBA `assets/icon.png` simgesi,
- `%100` anahtar eşitliğine sahip `locales/en-US.artloc` ve `locales/tr-TR.artloc` dil dosyaları,
- `ViewTree::getById`, `Tab`/`Shift+Tab` odak dolaşımı, `Tooltip` ipuçları, `AppSettings` kalıcılığı ve `Color::TRANSPARENT` buzlu cam geçirgenliği ile eksiksiz `src/{main,app,id}.rs` + `src/{data,models,controllers,layouts,views}/` yapısı.

---

## 7. Referans Uygulamalar ve Yol Haritası Uyumu

`apps/` altındaki tüm yerleşik grafik uygulamalar ve hibrit kabuk katmanları bu standartta geliştirilmiştir:
- **Referans Pilotlar:** [`apps/artan_calculator/`](../../../apps/artan_calculator/), [`apps/artan_notepad/`](../../../apps/artan_notepad/)
- **Çekirdek Sistem Uygulamaları:** [`apps/artan_filemanager/`](../../../apps/artan_filemanager/), [`apps/artan_monitor/`](../../../apps/artan_monitor/), [`apps/artan_settings/`](../../../apps/artan_settings/)
- **Üretkenlik & Medya Uygulamaları:** `artan_archive`, `artan_clock`, `artan_terminal`, `artan_devices`, `artan_installer`, `artan_uikit`, `artan_media`, `artan_photos`, `artan_video`, `artan_capture`, `artan_camera`
- **Hibrit Masaüstü ve Panel Kabuğu:** [`apps/artan_desktop/`](../../../apps/artan_desktop/), [`apps/artan_shell/`](../../../apps/artan_shell/)

Bu tek tip mimari, gelecekteki **Faz 26B — Artan Software Studio (`studio.artapp`)** yerel IDE'sinin GUI, CLI, sürücü (`.artdrv`) ve servis projelerini tek standart üzerinden oluşturup yönetmesini doğrudan destekler.

Ayrıca bakınız: [`APP-SDK-GUIDE.md`](APP-SDK-GUIDE.md) · [`APP-ARCHITECTURE.md`](../development/APP-ARCHITECTURE.md) · [`ARTAN-UI-TOOLKIT.md`](../artan-ui/ARTAN-UI-TOOLKIT.md)
