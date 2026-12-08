# Faz 7E — Artan UI Sistem Bileşen Kütüphanesi (`kernel/src/ui/kit/`)

Faz 7E ile Artan OS masaüstü uygulamalarının tamamında ortak kullanılabilecek, sıfır harici bağımlılıklı, `ArtanTheme` (**Aydınlık / Koyu Tema**) uyumlu ve kayan nokta (`f32`/`f64`) kullanmayan yerel **Artan UI Bileşen Kütüphanesi (`kernel/src/ui/kit/`)** geliştirilmiştir.

## 1. Çekirdek Girdi ve Yerleşim Altyapısı

- **İstemci Fare Yakalama & Hover (`WindowManager::client_capture`):** Pencere içine yapılan sol tık basılı tutma ve bırakma (`left_held`, `left_released`) olayları sürekli olarak ilgili pencereye iletilir; bu sayede `Slider` ve `ListView` kaydırma çubukları pencere sınırları dışına taşsa bile kesintisiz sürüklenebilir. Boşta fare hareketi yalnızca vurgulu (`hovered`) bileşen değiştiğinde sahneyi kirlettiğinden `O(1)` hızlı imleç yolu korunur.
- **Genişletilmiş Klavye Gezinme Tuşları (`kernel/src/drivers/keyboard.rs`):** `0xE0` PS/2 tarama kodları (`Yukarı`, `Aşağı`, `Sol`, `Sağ`, `Home`, `End`, `Delete`) Artan UI bileşenleri için çözümlenmiştir.
- **Bileşen Durum Koordinatörü (`UiContext`):** Pencere içi `hovered`, `pressed`, `focused` ve `open_popup` katman durumlarını tek merkezden yönetir.
- **Yerleşim Bileşeni (`Layout` — `LayoutDirection::Vertical | Horizontal`):** Piksel koordinatı elle hesaplamadan dikey (`Layout::vertical`) ve yatay (`Layout::horizontal`) akışlar, boşluklar ve eşit bölünmüş satır/sütun düzenleri (`Layout::split_equal`) kurmayı sağlar.

## 2. Artan UI Bileşenleri (`kernel/src/ui/kit/`)

| Dosya | Bileşenler | Özellikler |
| :--- | :--- | :--- |
| `kit/mod.rs` | `UiContext`, `WidgetEvent`, `TextTone`, `TextAlign` | Odak/hover/popup yönetimi, olay modeli, vektörel onay işareti (`✓`) ve ok (`v`/`^`). |
| `kit/layout.rs` | `Layout`, `LayoutDirection`, `Card`, `Label`, `Divider` | Dikey/yatay yerleşim akışı (`Layout`), buzlu cam veya gömülü kart (`Card`), hizalamalı metin etiketi (`Label`) ve ayırıcı çizgi (`Divider`). |
| `kit/button.rs` | `Button` (`Primary`, `Secondary`, `Ghost`, `Danger`, `Toggle`) | Üst cam parlaması, hover aydınlatma, basılı geri bildirim, devre dışı (*disabled*) durumu. |
| `kit/textbox.rs` | `TextBox` | Yanıp sönen imleç, fareyle imleç konumlandırma, yatay kaydırma, yer tutucu (*placeholder*), gizli şifre (`*`) kipi ve tek tık temizleme (`x`). |
| `kit/checkbox.rs` | `CheckBox`, `ToggleSwitch` | Vektörel onay kutusu ve modern hap biçimli kayan anahtar (*pill switch*). |
| `kit/selectbox.rs` | `SelectBox` | İki aşamalı z-katmanı (`handle_overlay_mouse` / `render_overlay`) ile diğer bileşenlerin üzerinde buzlu cam açılır liste. |
| `kit/slider.rs` | `Slider` | Sürekli fare sürükleme, adım yuvarlama (`step`), sağda birim rozeti (`px`, `%`) ve klavye ok tuşlarıyla ayarlama. |
| `kit/progress.rs` | `ProgressBar` (`Accent`, `Success`, `Warning`, `Danger`) | Belirli yüzde (`0..=100`) ve 50 FPS zamanlayıcı güdümlü belirsiz (*indeterminate*) tarama animasyonu. |
| `kit/tabs.rs` | `TabBar` | Bölümlenmiş buzlu cam sekme çubuğu ve aktif alt vurgu çizgisi. |
| `kit/listview.rs` | `ListView`, `ListItem` | Çok satırlı kaydırılabilir liste, rozet sütunu, orantılı dikey kaydırma çubuğu sürükleme ve klavye (`Yukarı`/`Aşağı`/`Home`/`End`) desteği. |

## 3. Uygulama Entegrasyonları

- **Görünüm ve Duvar Kağıdı (`SettingsApp` — `kernel/src/ui/apps/settings.rs`):** Tamamen Artan UI kütüphanesine geçirilerek **3 sekmeli** (`Genel`, `Efektler`, `Duvar Kagidi`) yapıya kavuşturuldu. `Efektler` sekmesinde buzlu cam bulanıklığı, saydamlık, gölge ve köşe yarıçapı canlı `Slider` kontrolleriyle anlık ayarlanabilir.
- **Artan UI Bileşen Vitrini (`UiKitDemoApp` — `kernel/src/ui/apps/uikit_demo.rs`):** Başlat Menüsü (`Artan UI Bilesenleri`) veya kabuktan `open uikit` komutuyla açılan, tüm Faz 7E bileşenlerini 3 sekmede etkileşimli olarak sunan vitrin uygulaması eklendi.
