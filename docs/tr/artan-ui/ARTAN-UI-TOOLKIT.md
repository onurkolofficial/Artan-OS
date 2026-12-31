# Artan UI Birleşik Bileşen Kütüphanesi (`artan-ui/`)

Artan OS'ta hem Ring 0 çekirdek masaüstü katmanları (Kilit Ekranı, `Alt+Tab`, Snap Layouts Flyout, Layer 5 OSD, sistem diyalogları, bağlam menüleri) hem de tüm Ring 3 `.artapp` uygulamaları sıfır harici bağımlılıklı, `ThemeMode` (**Aydınlık / Koyu Tema**) uyumlu ve saf tam sayılı (*integer-only*, `f32`/`f64` kullanmayan) tek kaynaklı **`artan-ui/`** kütüphanesini kullanır.

---

## 1. Çift Halka (*Cross-Ring*) Mimarisi

- **Tek Kaynaklı Çekirdek (`artan-ui/`):** Renk paleti (`color.rs`), animasyon eğrileri (`animation.rs`), **105 semantik simge** + vektör dış çizgi çizicisi (`icons.rs`), durum koordinatörü (`state.rs`), soyut çizim yüzeyi (`painter.rs`), çalışma zamanı kancaları (`runtime.rs`: `clipboard_*`, `shift_held`, `ctrl_held`) ve **39 bileşen modülü (`artan-ui/src/kit/`)** tek bir `#![no_std]` + `alloc` Rust paketinde toplanır.
- **Ring 0 Çekirdek Köprüsü (`kernel/src/ui/bridge.rs` — `KernelPainter`):** Çekirdek arayüz bileşenlerini doğrudan `Compositor` çerçeve arabelleğine çizer; eski `kernel/src/ui/kit/` klasörü tamamen kaldırılmıştır.
- **Ring 3 Uygulama Köprüsü (`sdk/libartan-ui` — `Canvas: UiPainter`):** Paylaşımlı bellek (`SHM`) yüzeyleri üzerinde çalışan `.artapp` uygulamalarına tüm 39 bileşeni, `CsdState` özel başlık çubuklarını, `DragRegionState` serbest sürüklemeyi, `TooltipState` ipuçlarını, `onCloseRequest` kaydedilmemiş değişiklik korumasını ve Ring 3 bağlam menüleri/dropdown'lar için `launcher_blur` / `launcher_alpha` ile senkronize **gerçek 2 geçişli premultiplied ayrılabilir tam sayılı arka plan bulanıklığı (`Canvas::blur_rounded_rect`) + gerçek Porter-Duff `SRC_OVER` alfa harmanlama + 3 katmanlı yumuşak gölge** desteğini sunar.

---

## 2. Çekirdek Modüller (`artan-ui/src/`)

| Modül | Sorumluluk |
| :--- | :--- |
| `color.rs` | `ThemeMode` (Aydınlık/Koyu), `Theme` (dinamik vurgu rengi, buzlu cam yüzey tonları, saydamlık), `Color`, `Rect`. |
| `painter.rs` | `UiPainter` soyut çizim trait'i (yuvarlatılmış dikdörtgen, buzlu cam dolgu, çizgi, halka, alfa harmanlama, Artan Sans TTF metin çizimi). |
| `animation.rs` | `Easing`, `ScalarTween`, `RectTween`, `HoverTransition` — 50 FPS zamanlayıcı güdümlü yumuşak geçişler. |
| `icons.rs` | **105 semantik `IconId`** (`/System/ui/Icons/*.png` 240 simgelik paket + saf tam sayılı vektör yedek) ve bağlam menüleri/paneller için tema uyumlu kenarlıklı **`draw_outline_icon`** SVG tarzı simge çizicisi (`Rename`, `Edit`, `Location`, `Vpn`, `Headphones`, `Speaker`, `Mic`, `MicOff`, `Camera` dâhil). |
| `keys.rs` | Çift halka standart klavye kısayol ve gezinme sabitleri (`CTRL_A/C/X/V/L/S/F/Z/Y/O/N/W/H/T`, `UP/DOWN/LEFT/RIGHT/HOME/END`, `PAGE_UP`, `PAGE_DOWN`, `ALT_F4`, `SUPER_TAP`, `SUPER_L`, `SUPER_D`, `F2`, `F5`). |
| `runtime.rs` | Çift halka çalışma zamanı kanca tablosu (`clipboard_get`, `clipboard_set`, `shift_held`, `ctrl_held`); Ring 0'da `kernel/src/ui/bridge.rs`, Ring 3'te `sdk/libartan-ui` tarafından başlatılır. |
| `state.rs` | `UiContext`, `UiState`, `MouseInput` — pencere içi `hovered`, `pressed`, `focused` ve açılır katman (*popup/overlay*) durum koordinasyonu. |

---

## 3. Birleşik Artan UI Bileşen Kiti (`artan-ui/src/kit/` — 39 Modül)

### Yerleşim ve Kapsayıcılar

| Dosya | Bileşen / Yardımcılar | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| `layout.rs` | `Layout`, `LayoutDirection` | Dikey/yatay akış yerleşimi, boşluk yönetimi ve eşit sütun/satır bölme. |
| `card.rs` | `draw_card`, `draw_divider`, `Divider` | Buzlu cam veya gömülü kart yüzeyi ve ince ayırıcı çizgi. |
| `sidebar.rs` | `Sidebar`, `SidebarStyle` (`Card` \| `Docked`), `draw_sidebar_*` | İki yerleşim tarzı destekli kenar çubuğu: kart biçimli (*Ayarlar*) ve bitişik dock biçimli (*Sistem İzleyici / Dosya Yöneticisi*); her iki kipte de tema uyumlu SVG tarzı çizgisel simgeler (`draw_outline_icon`), alt bilgi ayırıcısı ve bölüm başlıkları. |
| `subpage.rs` | `SubPage`, `SubPageAction`, `draw_subpage_nav_row` | Ayarlar gibi uygulamalarda iç içe alt ekran (*subpage*) geçişi; geri başlığı ve isteğe bağlı kenar çubuğu gizleme/gösterme desteği. |
| `scrollview.rs` | `ScrollState` | Fare tekerleği, sürüklenebilir orantılı kaydırma çubuğu ve içerik kırpma durumu. |
| `splitpane.rs` | `SplitPane`, `SplitOrientation` (`Horizontal` \| `Vertical`) | `ratio_permille` (`1..=999`) oranlı, minimum panel boyutlu, sürüklenebilir tutamaçlı saf tam sayılı iki bölmeli ayırıcı. |
| `tabbar.rs` | `TabBar`, `draw_tab_bar`, `interact_tab_bar` | `44px` yüksekliğinde buzlu cam sekme çubuğu, aktif sekme vurgusu ve kapatma/ekleme etkileşimi. |
| `tabstrip.rs` | `TabStrip`, `TabStripItem`, `TabStripAction`, `TabStripLayout` | Yatay kaydırılabilir CSD başlık sekme şeridi, taşma düğmeleri, ipuçları ve sekme açma/kapatma desteği. |
| `breadcrumb.rs` | `Breadcrumb`, `BreadcrumbItem`, `BreadcrumbAction` | `>` ayırıcılı tıklanabilir klasör yolu parçaları; boş alana tıklandığında elle yol düzenleme kipine geçiş. |

### Temel Girdi ve Seçim Kontrolleri

| Dosya | Bileşen / Yardımcılar | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| `button.rs` | `Button`, `ButtonVariant` (`Primary`, `Secondary`, `Ghost`, `Danger`, `Toggle`) | `44px` standart (`BUTTON_HEIGHT`), kompakt ve büyük yükseklikler; üst cam parlaması, hover ve devre dışı durumları. |
| `checkbox.rs` | `Checkbox`, `draw_checkbox`, `draw_checkbox_compact`, `CHECKBOX_HEIGHT` | `44px` standart etiketli onay kutusu (ve satır içi kompakt biçimi); onay işareti, odak/hover halkası ve devre dışı durumu. |
| `radio.rs` | `RadioButton`, `draw_radio`, `RADIO_HEIGHT` | `44px` karşılıklı dışlayıcı radyo düğmesi; dış halka, vurgu renginde iç nokta ve devre dışı durumu. |
| `toggle.rs` | `ToggleSwitch`, `draw_toggle` | `44px` yüksekliğinde modern hap biçimli kayan aç/kapat anahtarı. |
| `segmented.rs` | `SegmentedControl`, `draw_segmented_control` | Hem Ring 3 `UiState` (`interact`/`draw`) hem Ring 0 `UiContext` (`handle_mouse`/`render_animated`, örn. Özellikler diyaloğu) destekli çoklu seçenekli bölümlenmiş grup buton çubuğu. |
| `selectbox.rs` | `SelectBox`, `SELECT_BOX_MAX_VISIBLE` | `launcher_blur` / `launcher_alpha` uyumlu iki aşamalı bulanık cam seçim kutusu; kaydırılabilir açılır liste (`en fazla 8` görünür satır + kaydırma çubuğu, `on_scroll`) ve tam klavye gezinmesi (`on_key`: `Yukarı`/`Aşağı`/`Enter`/`Esc`). |
| `slider.rs` | `Slider`, `draw_slider` | Sürekli fare sürükleme yakalama, adım yuvarlama, birim rozeti ve klavye ok tuşu desteği. |
| `number_input.rs` | `NumberInput`, `NUMBER_INPUT_HEIGHT` | `-`/`+` adımlayıcılı, doğrudan rakam girişli, alt/üst sınır kırpmalı, birim ekli ve fare tekerleği destekli buzlu cam sayısal giriş (`<input type="number">`) bileşeni. |
| `colorpicker.rs` | `ColorPicker`, `ARTAN_ACCENT_SWATCHES`, `hsv_to_rgb24` | HSV renk tekerleği/doygunluk düzlemi, hazır Artan vurgu paleti ve tam sayılı RGB dönüşümü. |
| `textinput.rs` | `TextInput` | Tek satırlı metin alanı: yanıp sönen imleç, Ring 0 ve Ring 3 genelinde `Shift+Ok`/`Home`/`End`/`Tıklama` seçimi, çift/üçlü tık seçimi, sürükle-seç, şifre maskeleme ve pano (`Ctrl+C`/`V`/`X`). |
| `textbox.rs` | `TextBox` | Çok satırlı metin düzenleyici: satır numaraları, isteğe bağlı sözcük kaydırma (`word_wrap`, ortak `visual_segments` çizim ve tıklama eşlemesi), yatay otomatik kaydırma (`scroll_x`), `Ctrl+Sol/Sağ` kelime atlama (`Shift` seçimi korunur), `Shift+Ok`/`Home`/`End`/`PageUp`/`PageDown`, 64 seviyeli birleşik Geri Al/Yinele (`800ms` yazım gruplaması, `Ctrl+Z`/`Y`), Bul/Değiştir (`find_next`/`find_prev`/`replace_current`/`replace_all` + `case_sensitive`) ve I-Beam imleci. |

### Metin, Medya ve Durum Göstergeleri

| Dosya | Bileşen / Yardımcılar | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| `label.rs` | `Label`, `draw_label` | Semantik metin tonları ve hizalama seçenekleri. |
| `textview.rs` | `TextView`, `draw_text_view` | Çok satırlı salt okunur metin sarma ve gövde sunumu. |
| `imageview.rs` | `draw_image_view` | En-boy oranı korumalı (`Fit` / `Fill`), yakınlaştırma ve kaydırma destekli piksel/görsel görüntüleyici. |
| `progressbar.rs` | `draw_progress_bar` | Belirli yüzde (`0..=100`) ve 50 FPS animasyonlu belirsiz (*indeterminate*) tarama çubuğu. |
| `spinner.rs` | `draw_spinner` | Saf tam sayılı dönen yüklenme halkası (eşzamansız depolama taramasında kullanılır). |
| `stackedbar.rs` | `StackedBarSegment`, `draw_stacked_bar` | Orantılı renkli kategori çubuğu (Sistem Ayarları -> Depolama grafiği). |
| `tile.rs` | `Tile`, `draw_tile` | Hızlı Ayarlar ve kontrol panelleri için durum etiketli etkileşimli karo bileşeni. |

### Listeler, Tablolar ve Ayar Satırları

| Dosya | Bileşen / Yardımcılar | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| `listview.rs` | `ListView`, `ListItem`, `ListAction` | `44px` varsayılan satır yüksekliği, sağ rozetler, kaydırma çubuğu ve klavye gezinmesi. |
| `gridview.rs` | `GridView`, `GridItem`, `GridAction` | Çok sütunlu simge/küçük resim ızgarası, seçim vurgusu ve kaydırma desteği. |
| `tableview.rs` | `TableView`, `TableColumn`, `TableColSpec`, `SortDirection` | Sıralanabilir çok sütunlu tablo (`draw_sort_triangle`), kompakt/standart satır yüksekliği (*Dosya Yöneticisi* ve *Sistem İzleyici*). |
| `option_row.rs` | `OptionRow`, `SectionHeader`, `draw_option_row` | Sistem Ayarları için başlık, alt açıklama, simge ve sağ kontrol hizalamalı tekil ayar satırı. |
| `option_list.rs` | `OptionListItem`, `draw_option_list`, `interact_option_list` | Kutu içinde birleşik seçilebilir liste (kayıtlı Wi-Fi ağları, dil, klavye düzeni, ses çıkış aygıtı vb.). |

### Katmanlar, Menüler ve Sistem Geri Bildirimi

| Dosya | Bileşen / Yardımcılar | Öne Çıkan Özellikler |
| :--- | :--- | :--- |
| `contextmenu.rs` | `ContextMenuState`, `ContextMenuRow`, `MenuEntry` | `38px` satır yüksekliği (`CONTEXT_MENU_ITEM_HEIGHT`), tema uyumlu kenarlıklı SVG simgeler, devre dışı (`disabled`) öğe desteği, basamaklı alt menüler, klavye gezinmesi (`on_key`: `Yukarı`/`Aşağı`/`Sol`/`Sağ`/`Enter`/`Esc`, devre dışı satırları atlar), yukarı açılan menüler (`open_above_anchor`), panik-güvenli ekran sınırlandırma, işaretçi çıkışında anlık hover temizleme ve Ring 0/Ring 3 genelinde `launcher_blur` / `launcher_alpha` uyumlu gerçek bulanık cam yüzeyi. |
| `dialog.rs` | `draw_dialog_scrim`, `draw_dialog_shell`, `DialogTone` | Sistem geneli diyalog arka plan karartması ve buzlu cam kabuğu. |
| `modal.rs` | `ModalDialog`, `ModalKind`, `ModalResult` | Onay, metin girişi, hata, uyarı ve yönetici yetki yükselme (*sudo/admin*) diyalogları. |
| `toast.rs` | `draw_toast_card`, `draw_notification_card`, `ToastTone` | Sağ üst bildirim kartları ve kısa süreli durum bildirimleri. |
| `tooltip.rs` | `Tooltip`, `TooltipPlacement`, `compute_tooltip_rect`, `draw_tooltip` | `TOOLTIP_DELAY_MS` gecikmeli akıllı ekran sınırına oturan ipucu balonu (pencereler, paneller, başlatıcı ve uygulamalar). |
| `snapflyout.rs` | `SnapZone`, `SnapTile`, `draw_snap_flyout`, `draw_snap_preview` | Pencere büyütme düğmesi üzerinde bekleme ile açılan 4 düzen / 11 bölgeli pencere yaslama menüsü. |
| `osd.rs` | `OsdKind`, `draw_osd_pill`, `OSD_WIDTH`, `OSD_HEIGHT` | Layer 5 buzlu cam `Fn+` / medya tuşları için anlık **Ses Seviyesi**, **Sessiz** ve **Parlaklık** OSD göstergesi. |

---

## 4. Girdi, Odak ve Etkileşim Altyapısı

- **İstemci Fare Yakalama & Hover (`WindowManager::client_capture`):** Sol tık basılı tutma ve bırakma olayları pencere dışına taşılsa dahi ilgili bileşene kesintisiz aktarılır; `Slider`, `ScrollState` ve marquee seçimleri pürüzsüz çalışır.
- **Standart Ölçüler:** Etkileşimli kontroller genelinde tutarlı görsel ritim için buton, anahtar (`ToggleSwitch`), sekme (`TabBar`), bölünmüş kontrol (`SegmentedControl`) ve liste satırları `44px`; bağlam menüsü satırları ise `38px` (`CONTEXT_MENU_ITEM_HEIGHT`) olarak standartlaştırılmıştır.
- **Rehber ve UI Stüdyosu (`uikit.artapp`, `apps/artan_guide`):** Başlatıcı üzerinden veya `open uikit` komutuyla açılan **Artan Rehber ve UI Stüdyosu**, sistem hızlı başlangıç rehberi ile tüm temel bileşenlerin, temaların ve canlı durumların etkileşimli önizlemesini tek uygulamada sunar.
